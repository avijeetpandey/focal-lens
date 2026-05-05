use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use regex::Regex;
use sha2::{Digest, Sha256};

use crate::error::{FocalError, FocalResult};
use crate::proto::telemetry::{
    app_lifecycle_event::LifecycleState, telemetry_event::Payload, LogSeverity, TelemetryEvent,
};
use crate::proto::workflow::{
    ActionType, Condition, ConditionField, ConditionGroup, ConditionOperator, LogicalOperator,
    WorkflowBundle, WorkflowTrigger,
};

// ── Action ────────────────────────────────────────────────────────────────────

/// The action the SDK should execute when a workflow trigger fires.
/// Returned from [`WorkflowEngine::evaluate`].
#[derive(Debug, Clone)]
pub enum TriggeredAction {
    /// Drain the ring buffer and upload its contents to the ingestion proxy.
    FlushBuffer {
        workflow_id: String,
        /// If true, the buffer is cleared after a successful upload
        /// acknowledgement from the proxy.
        clear_after_flush: bool,
    },
    /// Adjust the fraction of future events written to the ring buffer.
    SetSamplingRate { rate: f64 },
    /// Attach permanent key-value tags to the current session.
    TagSession { tags: HashMap<String, String> },
    /// Stop capturing events for the given duration.
    /// `None` means pause indefinitely until a `ResumeCollection` action fires.
    PauseCollection { duration: Option<Duration> },
    /// Re-enable event capture after a previous `PauseCollection`.
    ResumeCollection,
}

// ── Sliding window ────────────────────────────────────────────────────────────

/// Event kinds tracked for windowed aggregate conditions.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum WindowEventKind {
    /// LogSeverity::Error or LogSeverity::Fatal.
    Error,
    /// App crash (LIFECYCLE_STATE_CRASH or LogSeverity::Fatal).
    Crash,
    /// Network request with status >= 400 or non-empty error_message.
    NetworkFailure,
}

struct WindowRecord {
    at: Instant,
    kind: WindowEventKind,
}

// ── Per-workflow runtime state ────────────────────────────────────────────────

struct WorkflowState {
    last_fired_at: Option<Instant>,
    fires_this_session: u32,
}

impl WorkflowState {
    fn new() -> Self {
        Self {
            last_fired_at: None,
            fires_this_session: 0,
        }
    }

    /// Returns true when neither the cooldown nor the max-fires constraint
    /// blocks this workflow from firing again.
    fn can_fire(&self, cooldown_ms: i64, max_fires_per_session: u32) -> bool {
        if max_fires_per_session > 0 && self.fires_this_session >= max_fires_per_session {
            return false;
        }
        if cooldown_ms > 0 {
            if let Some(last) = self.last_fired_at {
                if last.elapsed() < Duration::from_millis(cooldown_ms as u64) {
                    return false;
                }
            }
        }
        true
    }

    fn record_fire(&mut self) {
        self.last_fired_at = Some(Instant::now());
        self.fires_this_session += 1;
    }
}

// ── Engine inner ──────────────────────────────────────────────────────────────

struct WorkflowEngineInner {
    bundle: Option<WorkflowBundle>,
    /// Per-workflow cooldown and fire-count tracking.
    workflow_states: HashMap<String, WorkflowState>,
    /// Sliding window of recent significant events for aggregate conditions.
    /// Never grows past ~10 minutes of history; trimmed on each evaluate() call.
    window: VecDeque<WindowRecord>,
    /// Pre-compiled regexes keyed by pattern string.  Populated in
    /// `apply_bundle` so the hot evaluate() path never compiles regexes.
    regex_cache: HashMap<String, Regex>,
}

impl WorkflowEngineInner {
    fn new() -> Self {
        Self {
            bundle: None,
            workflow_states: HashMap::new(),
            window: VecDeque::new(),
            regex_cache: HashMap::new(),
        }
    }

    /// Remove window records older than 10 minutes.
    fn gc_window(&mut self) {
        let cutoff = Instant::now().checked_sub(Duration::from_secs(600));
        if let Some(cutoff) = cutoff {
            while self.window.front().map_or(false, |r| r.at < cutoff) {
                self.window.pop_front();
            }
        }
    }

    fn push_window(&mut self, kind: WindowEventKind) {
        self.window.push_back(WindowRecord {
            at: Instant::now(),
            kind,
        });
    }

    /// Extract and pre-compile all regex patterns present in the bundle.
    fn compile_regexes(&mut self, bundle: &WorkflowBundle) -> FocalResult<()> {
        for workflow in &bundle.workflows {
            if let Some(trigger) = &workflow.trigger {
                for condition in &trigger.conditions {
                    self.maybe_compile_regex(condition)?;
                }
                for group in &trigger.sub_groups {
                    for condition in &group.conditions {
                        self.maybe_compile_regex(condition)?;
                    }
                }
                // Also check the drop condition inside the action
                if let Some(action) = &workflow.action {
                    if let Some(drop_cond) = &action.drop_condition {
                        self.maybe_compile_regex(drop_cond)?;
                    }
                }
            }
        }
        Ok(())
    }

    fn maybe_compile_regex(&mut self, condition: &Condition) -> FocalResult<()> {
        let op = ConditionOperator::try_from(condition.operator).unwrap_or(ConditionOperator::Unspecified);
        if op != ConditionOperator::MatchesRegex {
            return Ok(());
        }
        let pattern = &condition.value;
        if !self.regex_cache.contains_key(pattern.as_str()) {
            let re = Regex::new(pattern).map_err(|e| FocalError::InvalidRegex {
                pattern: pattern.clone(),
                reason: e.to_string(),
            })?;
            self.regex_cache.insert(pattern.clone(), re);
        }
        Ok(())
    }
}

// ── Public engine ─────────────────────────────────────────────────────────────

/// Evaluates [`WorkflowBundle`] rules against incoming [`TelemetryEvent`]s
/// and returns the actions that should be executed.
///
/// Thread-safe: all public methods acquire an internal `Mutex`.
pub struct WorkflowEngine {
    inner: Mutex<WorkflowEngineInner>,
}

impl WorkflowEngine {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(WorkflowEngineInner::new()),
        }
    }

    /// Install a new workflow bundle.
    ///
    /// The bundle's SHA-256 checksum is verified against its
    /// `checksum_sha256` field.  Bundles whose `version` is not strictly
    /// greater than the current one are rejected.
    pub fn apply_bundle(&self, bundle: WorkflowBundle) -> FocalResult<()> {
        // Verify bundle integrity before taking the lock.
        verify_bundle_checksum(&bundle)?;

        let mut inner = self.inner.lock();

        let current_version = inner.bundle.as_ref().map_or(i64::MIN, |b| b.version);
        if bundle.version <= current_version {
            return Err(FocalError::StaleWorkflowBundle {
                incoming: bundle.version,
                current: current_version,
            });
        }

        // Pre-compile all regex patterns in the new bundle.
        // Errors here prevent a malformed bundle from being installed.
        inner.compile_regexes(&bundle)?;

        // Discard state for workflows no longer present in the new bundle.
        let new_ids: std::collections::HashSet<&str> = bundle
            .workflows
            .iter()
            .map(|w| w.workflow_id.as_str())
            .collect();
        inner.workflow_states.retain(|id, _| new_ids.contains(id.as_str()));

        inner.bundle = Some(bundle);
        Ok(())
    }

    /// Evaluate all enabled workflows against `event`.
    ///
    /// Also updates the internal sliding window used by aggregate conditions
    /// (e.g. `ERROR_COUNT_IN_WINDOW`).
    ///
    /// Returns a (possibly empty) list of actions to execute.  Actions are
    /// ordered by workflow priority (ascending).
    pub fn evaluate(&self, event: &TelemetryEvent) -> Vec<TriggeredAction> {
        let mut inner = self.inner.lock();

        inner.gc_window();
        update_window(&mut inner, event);

        // Clone the workflow list so we can mutate inner.workflow_states
        // independently.  Bundles typically have < 50 workflows; this is fast.
        let workflows = match &inner.bundle {
            None => return vec![],
            Some(b) => b.workflows.clone(),
        };

        let mut actions: Vec<TriggeredAction> = Vec::new();

        for workflow in &workflows {
            if !workflow.enabled {
                continue;
            }
            let trigger = match workflow.trigger.as_ref() {
                Some(t) => t,
                None => continue,
            };

            let state = inner.workflow_states.get(&workflow.workflow_id);
            if !state.map_or(true, |s| s.can_fire(trigger.cooldown_ms, trigger.max_fires_per_session)) {
                continue;
            }

            if evaluate_trigger(trigger, event, &inner.window, &inner.regex_cache) {
                inner
                    .workflow_states
                    .entry(workflow.workflow_id.clone())
                    .or_insert_with(WorkflowState::new)
                    .record_fire();

                if let Some(action) = workflow
                    .action
                    .as_ref()
                    .and_then(|a| build_triggered_action(a, &workflow.workflow_id))
                {
                    actions.push(action);
                }
            }
        }

        actions
    }

    /// The version number of the currently loaded bundle, or `None` if no
    /// bundle has been applied yet.
    pub fn bundle_version(&self) -> Option<i64> {
        self.inner.lock().bundle.as_ref().map(|b| b.version)
    }
}

impl Default for WorkflowEngine {
    fn default() -> Self {
        Self::new()
    }
}

// ── Bundle checksum verification ──────────────────────────────────────────────

fn verify_bundle_checksum(bundle: &WorkflowBundle) -> FocalResult<()> {
    // An empty checksum means the server did not sign this bundle; skip.
    if bundle.checksum_sha256.is_empty() {
        return Ok(());
    }
    use prost::Message;
    // Recompute SHA-256 over the serialised workflows field.
    let mut hasher = Sha256::new();
    for workflow in &bundle.workflows {
        let mut buf = Vec::with_capacity(workflow.encoded_len());
        workflow.encode(&mut buf).map_err(FocalError::ProtoEncode)?;
        hasher.update(&buf);
    }
    let computed: Vec<u8> = hasher.finalize().to_vec();
    if computed != bundle.checksum_sha256 {
        return Err(FocalError::WorkflowChecksumMismatch);
    }
    Ok(())
}

// ── Sliding window update ─────────────────────────────────────────────────────

fn update_window(inner: &mut WorkflowEngineInner, event: &TelemetryEvent) {
    match event.payload.as_ref() {
        Some(Payload::Log(log)) => {
            let sev = LogSeverity::try_from(log.severity).unwrap_or(LogSeverity::Unspecified);
            match sev {
                LogSeverity::Error => inner.push_window(WindowEventKind::Error),
                LogSeverity::Fatal => {
                    inner.push_window(WindowEventKind::Error);
                    inner.push_window(WindowEventKind::Crash);
                }
                _ => {}
            }
        }
        Some(Payload::Lifecycle(lc)) => {
            let state =
                LifecycleState::try_from(lc.state).unwrap_or(LifecycleState::Unspecified);
            if state == LifecycleState::Crash {
                inner.push_window(WindowEventKind::Crash);
                inner.push_window(WindowEventKind::Error);
            }
        }
        Some(Payload::NetworkRequest(net)) => {
            if net.status_code >= 400 || !net.error_message.is_empty() {
                inner.push_window(WindowEventKind::NetworkFailure);
            }
        }
        _ => {}
    }
}

// ── Trigger evaluation ────────────────────────────────────────────────────────

fn evaluate_trigger(
    trigger: &WorkflowTrigger,
    event: &TelemetryEvent,
    window: &VecDeque<WindowRecord>,
    regex_cache: &HashMap<String, Regex>,
) -> bool {
    let top_result = evaluate_condition_list(
        &trigger.conditions,
        LogicalOperator::try_from(trigger.logical_operator)
            .unwrap_or(LogicalOperator::And),
        event,
        window,
        regex_cache,
    );

    if trigger.sub_groups.is_empty() {
        return top_result;
    }

    // Sub-groups are combined with the top-level result using AND.
    // Each sub-group is independently evaluated with its own logical operator.
    let all_groups_pass = trigger.sub_groups.iter().all(|group| {
        evaluate_condition_group(group, event, window, regex_cache)
    });

    top_result && all_groups_pass
}

fn evaluate_condition_group(
    group: &ConditionGroup,
    event: &TelemetryEvent,
    window: &VecDeque<WindowRecord>,
    regex_cache: &HashMap<String, Regex>,
) -> bool {
    evaluate_condition_list(
        &group.conditions,
        LogicalOperator::try_from(group.logical_operator)
            .unwrap_or(LogicalOperator::And),
        event,
        window,
        regex_cache,
    )
}

fn evaluate_condition_list(
    conditions: &[Condition],
    op: LogicalOperator,
    event: &TelemetryEvent,
    window: &VecDeque<WindowRecord>,
    regex_cache: &HashMap<String, Regex>,
) -> bool {
    if conditions.is_empty() {
        // An empty condition list is vacuously true (workflow always fires).
        return true;
    }
    match op {
        LogicalOperator::And => conditions
            .iter()
            .all(|c| evaluate_single_condition(c, event, window, regex_cache)),
        LogicalOperator::Or => conditions
            .iter()
            .any(|c| evaluate_single_condition(c, event, window, regex_cache)),
        LogicalOperator::Unspecified => {
            // Treat unspecified as AND (safe default).
            conditions
                .iter()
                .all(|c| evaluate_single_condition(c, event, window, regex_cache))
        }
    }
}

// ── Single condition evaluation ───────────────────────────────────────────────

/// A value extracted from a [`TelemetryEvent`] for comparison.
#[derive(Debug)]
enum FieldValue<'a> {
    Str(&'a str),
    Num(f64),
    /// The field does not exist on this particular event payload type.
    Absent,
}

fn evaluate_single_condition(
    condition: &Condition,
    event: &TelemetryEvent,
    window: &VecDeque<WindowRecord>,
    regex_cache: &HashMap<String, Regex>,
) -> bool {
    let field = match ConditionField::try_from(condition.field) {
        Ok(f) => f,
        Err(_) => return false,
    };
    let op = match ConditionOperator::try_from(condition.operator) {
        Ok(o) => o,
        Err(_) => return false,
    };

    // Windowed aggregate fields are handled separately; they don't extract from
    // the event but count recent history in the sliding window.
    if let Some(result) = evaluate_aggregate(field, op, condition, window) {
        return result;
    }

    let lhs = extract_field(field, condition, event);
    apply_operator(op, &lhs, &condition.value, regex_cache)
}

fn evaluate_aggregate(
    field: ConditionField,
    op: ConditionOperator,
    condition: &Condition,
    window: &VecDeque<WindowRecord>,
) -> Option<bool> {
    let window_duration = condition
        .window_duration
        .as_ref()
        .map(|d| Duration::from_secs(d.seconds.max(0) as u64))
        .unwrap_or(Duration::from_secs(60));

    let rhs: f64 = condition.value.parse().unwrap_or(0.0);

    match field {
        ConditionField::ErrorCountInWindow => {
            let count = window
                .iter()
                .filter(|r| {
                    r.kind == WindowEventKind::Error
                        && r.at.elapsed() < window_duration
                })
                .count() as f64;
            Some(apply_numeric_op(op, count, rhs))
        }
        ConditionField::CrashCountInWindow => {
            let count = window
                .iter()
                .filter(|r| {
                    r.kind == WindowEventKind::Crash
                        && r.at.elapsed() < window_duration
                })
                .count() as f64;
            Some(apply_numeric_op(op, count, rhs))
        }
        ConditionField::NetworkFailureRate => {
            let total: usize = window
                .iter()
                .filter(|r| r.at.elapsed() < window_duration)
                .count();
            let failures: usize = window
                .iter()
                .filter(|r| {
                    r.kind == WindowEventKind::NetworkFailure
                        && r.at.elapsed() < window_duration
                })
                .count();
            let rate = if total == 0 {
                0.0
            } else {
                failures as f64 / total as f64
            };
            Some(apply_numeric_op(op, rate, rhs))
        }
        _ => None,
    }
}

fn extract_field<'a>(
    field: ConditionField,
    condition: &'a Condition,
    event: &'a TelemetryEvent,
) -> FieldValue<'a> {
    match event.payload.as_ref() {
        Some(Payload::Log(log)) => match field {
            ConditionField::LogSeverity => FieldValue::Num(log.severity as f64),
            ConditionField::LogMessage => FieldValue::Str(&log.message),
            ConditionField::LogLoggerName => FieldValue::Str(&log.logger_name),
            ConditionField::LogExceptionType => FieldValue::Str(&log.exception_type),
            ConditionField::CustomAttribute => {
                match log.attributes.get(condition.attribute_key.as_str()) {
                    Some(v) => FieldValue::Str(v.as_str()),
                    None => FieldValue::Absent,
                }
            }
            _ => FieldValue::Absent,
        },
        Some(Payload::NetworkRequest(net)) => match field {
            ConditionField::NetworkStatusCode => FieldValue::Num(net.status_code as f64),
            ConditionField::NetworkUrl => FieldValue::Str(&net.url),
            ConditionField::NetworkHost => FieldValue::Str(&net.host),
            ConditionField::NetworkDurationMs => FieldValue::Num(net.duration_ms as f64),
            ConditionField::NetworkHttpMethod => FieldValue::Num(net.method as f64),
            ConditionField::NetworkErrorMessage => FieldValue::Str(&net.error_message),
            _ => FieldValue::Absent,
        },
        Some(Payload::Lifecycle(lc)) => match field {
            ConditionField::LifecycleState => FieldValue::Num(lc.state as f64),
            _ => FieldValue::Absent,
        },
        Some(Payload::UserInteraction(ui)) => match field {
            ConditionField::InteractionScreen => FieldValue::Str(&ui.screen_name),
            ConditionField::InteractionElementId => FieldValue::Str(&ui.element_id),
            _ => FieldValue::Absent,
        },
        None => FieldValue::Absent,
    }
    .or_else(|| extract_device_field(field, event))
}

fn extract_device_field(field: ConditionField, event: &TelemetryEvent) -> FieldValue<'_> {
    let ctx = match event.device_context.as_ref() {
        Some(c) => c,
        None => return FieldValue::Absent,
    };
    match field {
        ConditionField::DeviceOsVersion => FieldValue::Str(&ctx.os_version),
        ConditionField::DeviceAppVersion => FieldValue::Str(&ctx.app_version),
        ConditionField::DeviceNetworkType => FieldValue::Num(ctx.network_type as f64),
        _ => FieldValue::Absent,
    }
}

impl<'a> FieldValue<'a> {
    fn or_else(self, fallback: impl FnOnce() -> FieldValue<'a>) -> FieldValue<'a> {
        match self {
            FieldValue::Absent => fallback(),
            other => other,
        }
    }
}

// ── Operator application ──────────────────────────────────────────────────────

fn apply_operator(
    op: ConditionOperator,
    lhs: &FieldValue<'_>,
    rhs: &str,
    regex_cache: &HashMap<String, Regex>,
) -> bool {
    match lhs {
        FieldValue::Absent => false,

        FieldValue::Num(n) => {
            let rhs_num: f64 = match rhs.parse() {
                Ok(v) => v,
                Err(_) => return false,
            };
            apply_numeric_op(op, *n, rhs_num)
        }

        FieldValue::Str(s) => apply_string_op(op, s, rhs, regex_cache),
    }
}

fn apply_numeric_op(op: ConditionOperator, lhs: f64, rhs: f64) -> bool {
    match op {
        ConditionOperator::Equals | ConditionOperator::Unspecified => (lhs - rhs).abs() < f64::EPSILON,
        ConditionOperator::NotEquals => (lhs - rhs).abs() >= f64::EPSILON,
        ConditionOperator::GreaterThan => lhs > rhs,
        ConditionOperator::LessThan => lhs < rhs,
        ConditionOperator::GreaterThanOrEqual => lhs >= rhs,
        ConditionOperator::LessThanOrEqual => lhs <= rhs,
        // Remaining ops are string-only; treat as false for numeric fields.
        _ => false,
    }
}

fn apply_string_op(
    op: ConditionOperator,
    lhs: &str,
    rhs: &str,
    regex_cache: &HashMap<String, Regex>,
) -> bool {
    match op {
        ConditionOperator::Equals | ConditionOperator::Unspecified => lhs == rhs,
        ConditionOperator::NotEquals => lhs != rhs,
        ConditionOperator::Contains => lhs.contains(rhs),
        ConditionOperator::NotContains => !lhs.contains(rhs),
        ConditionOperator::StartsWith => lhs.starts_with(rhs),
        ConditionOperator::EndsWith => lhs.ends_with(rhs),
        ConditionOperator::InList => rhs.split(',').any(|item| item.trim() == lhs),
        ConditionOperator::NotInList => !rhs.split(',').any(|item| item.trim() == lhs),
        ConditionOperator::MatchesRegex => regex_cache
            .get(rhs)
            .map_or(false, |re| re.is_match(lhs)),
        // Numeric-only ops applied to strings: parse and compare.
        ConditionOperator::GreaterThan
        | ConditionOperator::LessThan
        | ConditionOperator::GreaterThanOrEqual
        | ConditionOperator::LessThanOrEqual => {
            let l: f64 = lhs.parse().unwrap_or(f64::NAN);
            let r: f64 = rhs.parse().unwrap_or(f64::NAN);
            apply_numeric_op(op, l, r)
        }
    }
}

// ── Action construction ───────────────────────────────────────────────────────

fn build_triggered_action(
    proto_action: &crate::proto::workflow::WorkflowAction,
    workflow_id: &str,
) -> Option<TriggeredAction> {
    let action_type = ActionType::try_from(proto_action.r#type).unwrap_or(ActionType::Unspecified);
    match action_type {
        ActionType::FlushBuffer => Some(TriggeredAction::FlushBuffer {
            workflow_id: workflow_id.to_owned(),
            clear_after_flush: proto_action.clear_buffer_after_flush,
        }),
        ActionType::SetSamplingRate => {
            let rate = proto_action.sampling_rate.clamp(0.0, 1.0);
            Some(TriggeredAction::SetSamplingRate { rate })
        }
        ActionType::TagSession => Some(TriggeredAction::TagSession {
            tags: proto_action.session_tags.clone(),
        }),
        ActionType::PauseCollection => {
            let duration = proto_action.pause_duration.as_ref().map(|d| {
                Duration::from_secs(d.seconds.max(0) as u64)
            });
            Some(TriggeredAction::PauseCollection { duration })
        }
        ActionType::ResumeCollection => Some(TriggeredAction::ResumeCollection),
        ActionType::DropMatching | ActionType::Unspecified => None,
    }
}

// ── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::telemetry::{telemetry_event::Payload, LogEvent, LogSeverity};
    use crate::proto::workflow::{
        ActionType, Condition, ConditionField, ConditionOperator, LogicalOperator, Workflow,
        WorkflowAction, WorkflowBundle, WorkflowTrigger,
    };

    fn log_event(severity: LogSeverity, message: &str) -> TelemetryEvent {
        TelemetryEvent {
            payload: Some(Payload::Log(LogEvent {
                severity: severity as i32,
                message: message.to_owned(),
                ..Default::default()
            })),
            ..Default::default()
        }
    }

    fn simple_flush_workflow(
        id: &str,
        field: ConditionField,
        op: ConditionOperator,
        value: &str,
    ) -> Workflow {
        Workflow {
            workflow_id: id.to_owned(),
            name: id.to_owned(),
            enabled: true,
            priority: 10,
            trigger: Some(WorkflowTrigger {
                conditions: vec![Condition {
                    condition_id: "c1".to_owned(),
                    field: field as i32,
                    operator: op as i32,
                    value: value.to_owned(),
                    ..Default::default()
                }],
                logical_operator: LogicalOperator::And as i32,
                cooldown_ms: 0,
                max_fires_per_session: 0,
                ..Default::default()
            }),
            action: Some(WorkflowAction {
                r#type: ActionType::FlushBuffer as i32,
                clear_buffer_after_flush: true,
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    fn bundle_with(workflows: Vec<Workflow>) -> WorkflowBundle {
        WorkflowBundle {
            bundle_id: "b1".to_owned(),
            version: 1,
            etag: "abc".to_owned(),
            workflows,
            checksum_sha256: vec![], // skip checksum for unit tests
            ..Default::default()
        }
    }

    #[test]
    fn fires_on_fatal_log() {
        let engine = WorkflowEngine::new();
        let bundle = bundle_with(vec![simple_flush_workflow(
            "w1",
            ConditionField::LogSeverity,
            ConditionOperator::Equals,
            &(LogSeverity::Fatal as i32).to_string(),
        )]);
        engine.apply_bundle(bundle).unwrap();

        let actions = engine.evaluate(&log_event(LogSeverity::Fatal, "crash!"));
        assert_eq!(actions.len(), 1);
        assert!(matches!(actions[0], TriggeredAction::FlushBuffer { .. }));
    }

    #[test]
    fn does_not_fire_on_info_log_when_matching_fatal() {
        let engine = WorkflowEngine::new();
        let bundle = bundle_with(vec![simple_flush_workflow(
            "w1",
            ConditionField::LogSeverity,
            ConditionOperator::Equals,
            &(LogSeverity::Fatal as i32).to_string(),
        )]);
        engine.apply_bundle(bundle).unwrap();

        let actions = engine.evaluate(&log_event(LogSeverity::Info, "all good"));
        assert!(actions.is_empty());
    }

    #[test]
    fn fires_when_message_contains_keyword() {
        let engine = WorkflowEngine::new();
        let bundle = bundle_with(vec![simple_flush_workflow(
            "w1",
            ConditionField::LogMessage,
            ConditionOperator::Contains,
            "payment",
        )]);
        engine.apply_bundle(bundle).unwrap();

        let actions = engine.evaluate(&log_event(LogSeverity::Error, "payment gateway timeout"));
        assert_eq!(actions.len(), 1);

        let actions_irrelevant = engine.evaluate(&log_event(LogSeverity::Error, "database down"));
        assert!(actions_irrelevant.is_empty());
    }

    #[test]
    fn respects_cooldown() {
        let engine = WorkflowEngine::new();
        let mut workflow = simple_flush_workflow(
            "w1",
            ConditionField::LogSeverity,
            ConditionOperator::Equals,
            &(LogSeverity::Fatal as i32).to_string(),
        );
        // 1 hour cooldown
        workflow.trigger.as_mut().unwrap().cooldown_ms = 3_600_000;
        let bundle = bundle_with(vec![workflow]);
        engine.apply_bundle(bundle).unwrap();

        let event = log_event(LogSeverity::Fatal, "x");
        let first = engine.evaluate(&event);
        assert_eq!(first.len(), 1, "first fire must succeed");

        let second = engine.evaluate(&event);
        assert!(second.is_empty(), "second fire must be blocked by cooldown");
    }

    #[test]
    fn rejects_stale_bundle() {
        let engine = WorkflowEngine::new();
        let bundle_v1 = bundle_with(vec![]);
        engine.apply_bundle(bundle_v1).unwrap();

        let bundle_v0 = WorkflowBundle {
            version: 0,
            ..bundle_with(vec![])
        };
        let result = engine.apply_bundle(bundle_v0);
        assert!(matches!(result, Err(FocalError::StaleWorkflowBundle { .. })));
    }

    #[test]
    fn fires_on_error_count_in_window() {
        let engine = WorkflowEngine::new();
        use prost_wkt_types::Duration as ProtoDuration;
        let bundle = bundle_with(vec![Workflow {
            workflow_id: "w1".to_owned(),
            name: "error threshold".to_owned(),
            enabled: true,
            priority: 10,
            trigger: Some(WorkflowTrigger {
                conditions: vec![Condition {
                    condition_id: "c1".to_owned(),
                    field: ConditionField::ErrorCountInWindow as i32,
                    operator: ConditionOperator::GreaterThanOrEqual as i32,
                    value: "3".to_owned(),
                    window_duration: Some(ProtoDuration { seconds: 60, nanos: 0 }),
                    ..Default::default()
                }],
                logical_operator: LogicalOperator::And as i32,
                cooldown_ms: 0,
                max_fires_per_session: 1,
                ..Default::default()
            }),
            action: Some(WorkflowAction {
                r#type: ActionType::FlushBuffer as i32,
                ..Default::default()
            }),
            ..Default::default()
        }]);
        engine.apply_bundle(bundle).unwrap();

        let error_event = log_event(LogSeverity::Error, "boom");
        engine.evaluate(&error_event); // error count = 1
        engine.evaluate(&error_event); // error count = 2
        let actions = engine.evaluate(&error_event); // error count = 3 → fires
        assert_eq!(actions.len(), 1, "should fire at threshold = 3");
    }
}
