/// One-shot binary to seed a workflow bundle into a running focal-proxy.
/// Usage: cargo run -p focal-proxy --bin seed_workflows [proxy_url]
use focal_core::proto::workflow::{
    ActionType, Condition, ConditionField, ConditionOperator, Workflow, WorkflowAction,
    WorkflowBundle, WorkflowTrigger,
};
use prost::Message;

#[tokio::main]
async fn main() {
    let proxy = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "http://localhost:8080".to_owned());

    let bundle = WorkflowBundle {
        bundle_id: "bundle-seed-v3".to_owned(),
        version: 3,
        workflows: vec![
            Workflow {
                workflow_id: "wf-monitor-errors".to_owned(),
                name: "Monitor Error Rate".to_owned(),
                description: "Flush immediately when 5+ errors are seen in a session".to_owned(),
                enabled: true,
                priority: 1,
                trigger: Some(WorkflowTrigger {
                    conditions: vec![Condition {
                        condition_id: "cond-err-count".to_owned(),
                        field: ConditionField::ErrorCountInWindow as i32,
                        operator: ConditionOperator::GreaterThanOrEqual as i32,
                        value: "5".to_owned(),
                        ..Default::default()
                    }],
                    cooldown_ms: 30_000,
                    max_fires_per_session: 10,
                    ..Default::default()
                }),
                action: Some(WorkflowAction {
                    r#type: ActionType::FlushBuffer as i32,
                    clear_buffer_after_flush: false,
                    ..Default::default()
                }),
                ..Default::default()
            },
            Workflow {
                workflow_id: "wf-high-latency".to_owned(),
                name: "High Latency Detector".to_owned(),
                description: "Flush when a network request exceeds 1 000 ms".to_owned(),
                enabled: true,
                priority: 2,
                trigger: Some(WorkflowTrigger {
                    conditions: vec![Condition {
                        condition_id: "cond-latency".to_owned(),
                        field: ConditionField::NetworkDurationMs as i32,
                        operator: ConditionOperator::GreaterThanOrEqual as i32,
                        value: "1000".to_owned(),
                        ..Default::default()
                    }],
                    cooldown_ms: 60_000,
                    max_fires_per_session: 5,
                    ..Default::default()
                }),
                action: Some(WorkflowAction {
                    r#type: ActionType::FlushBuffer as i32,
                    sampling_rate: 1.0,
                    ..Default::default()
                }),
                ..Default::default()
            },
            Workflow {
                workflow_id: "wf-crash-recovery".to_owned(),
                name: "Crash Recovery".to_owned(),
                description: "On crash: flush all buffered events and tag the session".to_owned(),
                enabled: true,
                priority: 0,
                trigger: Some(WorkflowTrigger {
                    conditions: vec![Condition {
                        condition_id: "cond-crash".to_owned(),
                        field: ConditionField::LifecycleState as i32,
                        operator: ConditionOperator::Equals as i32,
                        value: "app_crash".to_owned(),
                        ..Default::default()
                    }],
                    cooldown_ms: 0,
                    max_fires_per_session: 1,
                    ..Default::default()
                }),
                action: Some(WorkflowAction {
                    r#type: ActionType::FlushBuffer as i32,
                    clear_buffer_after_flush: true,
                    ..Default::default()
                }),
                ..Default::default()
            },
            Workflow {
                workflow_id: "wf-low-network".to_owned(),
                name: "Low Network Sampler".to_owned(),
                description: "Reduce sampling to 20% when network failure rate > 50%".to_owned(),
                enabled: false,
                priority: 3,
                trigger: Some(WorkflowTrigger {
                    conditions: vec![Condition {
                        condition_id: "cond-net-fail".to_owned(),
                        field: ConditionField::NetworkFailureRate as i32,
                        operator: ConditionOperator::GreaterThan as i32,
                        value: "0.5".to_owned(),
                        ..Default::default()
                    }],
                    cooldown_ms: 120_000,
                    max_fires_per_session: 3,
                    ..Default::default()
                }),
                action: Some(WorkflowAction {
                    r#type: ActionType::SetSamplingRate as i32,
                    sampling_rate: 0.2,
                    ..Default::default()
                }),
                ..Default::default()
            },
        ],
        ..Default::default()
    };

    let mut bytes = Vec::with_capacity(bundle.encoded_len());
    bundle.encode(&mut bytes).expect("encode bundle");

    let client = reqwest::Client::new();
    let url = format!("{proxy}/v1/workflows/default");

    let resp = client
        .put(&url)
        .header("Content-Type", "application/x-protobuf")
        .body(bytes)
        .send()
        .await
        .expect("send request");

    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();
    println!("PUT {url} → {status}");
    println!("{body}");
}
