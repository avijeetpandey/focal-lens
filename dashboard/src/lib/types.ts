// ── Proxy API types ────────────────────────────────────────────────────────────
// These mirror the JSON shapes returned by focal-proxy endpoints.

export interface BatchMeta {
  batch_id: string;
  received_at: string;      // ISO-8601
  device_id: string;
  app_version: string;
  os_name: string;
  event_count: number;
  flush_reason: string;
  flush_trigger_workflow_id: string;
  sdk_version: string;
  compressed_bytes: number;
}

export interface ProxyStats {
  total_batches: number;
  total_events: number;
  total_compressed_bytes: number;
  unique_device_count: number;
}

export interface HealthResponse {
  status: "ok" | "degraded";
  version: string;
}

// ── Event shapes ───────────────────────────────────────────────────────────────

export type EventKind = "log" | "network" | "interaction" | "lifecycle" | "unknown";
export type SeverityLevel = "trace" | "debug" | "info" | "warn" | "error" | "fatal";

export interface BatchEvent {
  event_id: string;
  sequence_number: number;
  monotonic_ns: number;
  kind: EventKind;
  severity: SeverityLevel;
  message: string;
  extra: Record<string, unknown>;
}

export interface BatchEventsResponse {
  batch_id: string;
  events: BatchEvent[];
}

// ── Workflow types ─────────────────────────────────────────────────────────────

export interface WorkflowCondition {
  field: string;
  operator: string;
  value: string;
}

export interface WorkflowTrigger {
  conditions: WorkflowCondition[];
  cooldown_ms: number;
  max_fires_per_session: number;
}

export interface WorkflowAction {
  type: number;
  sampling_rate?: number;
  clear_buffer_after_flush?: boolean;
}

export interface Workflow {
  workflow_id: string;
  name: string;
  description: string;
  enabled: boolean;
  priority: number;
  trigger?: WorkflowTrigger;
  action?: WorkflowAction;
}

export interface WorkflowBundle {
  bundle_id: string;
  version: number;
  workflows: Workflow[];
  checksum_sha256: string;
  etag?: string; // client-side, from ETag response header
}

// ── Helpers ────────────────────────────────────────────────────────────────────

export const SEVERITY_COLORS: Record<SeverityLevel, string> = {
  trace: "#94a3b8",
  debug: "#64748b",
  info:  "#22c55e",
  warn:  "#f59e0b",
  error: "#ef4444",
  fatal: "#7c3aed",
};

export const SEVERITY_BG: Record<SeverityLevel, string> = {
  trace: "bg-slate-500/10 text-slate-400 border-slate-500/20",
  debug: "bg-slate-600/10 text-slate-500 border-slate-600/20",
  info:  "bg-green-500/10 text-green-400 border-green-500/20",
  warn:  "bg-amber-500/10 text-amber-400 border-amber-500/20",
  error: "bg-red-500/10  text-red-400  border-red-500/20",
  fatal: "bg-violet-600/10 text-violet-400 border-violet-600/20",
};

export const HTTP_METHOD_COLORS: Record<string, string> = {
  GET:     "bg-blue-500/10 text-blue-400 border-blue-500/20",
  POST:    "bg-green-500/10 text-green-400 border-green-500/20",
  PUT:     "bg-amber-500/10 text-amber-400 border-amber-500/20",
  PATCH:   "bg-orange-500/10 text-orange-400 border-orange-500/20",
  DELETE:  "bg-red-500/10 text-red-400 border-red-500/20",
  HEAD:    "bg-slate-500/10 text-slate-400 border-slate-500/20",
  OPTIONS: "bg-slate-500/10 text-slate-400 border-slate-500/20",
};
