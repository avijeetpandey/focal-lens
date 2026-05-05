// Recent flushes table — Phase 5 wires this to the focal-proxy /v1/batches endpoint.
// For Phase 1 it renders the correct UI shape with empty-state handling.

import { cn } from "@/lib/utils";

interface FlushRecord {
  batchId: string;
  flushedAt: string;
  deviceId: string;
  eventCount: number;
  triggerWorkflow: string;
  sizeKb: number;
}

// Placeholder rows used until the API is wired in Phase 5.
const EMPTY_ROWS: FlushRecord[] = [];

function StatusBadge({ label }: { label: string }) {
  return (
    <span className="inline-flex items-center rounded-full bg-green-900/40 px-2 py-0.5 text-xs font-medium text-green-400 ring-1 ring-inset ring-green-500/30">
      {label}
    </span>
  );
}

export function RecentFlushesTable() {
  const rows = EMPTY_ROWS;

  return (
    <div className="rounded-lg border border-slate-800 bg-slate-900">
      <div className="border-b border-slate-800 px-4 py-3">
        <h2 className="text-sm font-semibold text-slate-100">Recent Flushes</h2>
        <p className="text-xs text-slate-500">
          Latest TelemetryBatch payloads received by the ingestion proxy.
        </p>
      </div>

      <div className="overflow-x-auto">
        <table className="w-full text-sm">
          <thead>
            <tr className="border-b border-slate-800 text-left">
              {["Batch ID", "Flushed At", "Device", "Events", "Trigger", "Size"].map(
                (heading) => (
                  <th
                    key={heading}
                    className="px-4 py-2.5 font-medium text-slate-500"
                  >
                    {heading}
                  </th>
                )
              )}
            </tr>
          </thead>
          <tbody>
            {rows.length === 0 ? (
              <tr>
                <td
                  colSpan={6}
                  className="px-4 py-8 text-center text-sm text-slate-600"
                >
                  No flushes received yet. Connect a device and trigger a flush
                  to see data here.
                </td>
              </tr>
            ) : (
              rows.map((row, idx) => (
                <tr
                  key={row.batchId}
                  className={cn(
                    "transition-colors hover:bg-slate-800/50",
                    idx !== rows.length - 1 && "border-b border-slate-800/60"
                  )}
                >
                  <td className="px-4 py-2.5 font-mono text-xs text-slate-400">
                    {row.batchId.slice(0, 8)}…
                  </td>
                  <td className="px-4 py-2.5 text-slate-300">{row.flushedAt}</td>
                  <td className="px-4 py-2.5 font-mono text-xs text-slate-400">
                    {row.deviceId.slice(0, 8)}…
                  </td>
                  <td className="px-4 py-2.5 tabular-nums text-slate-300">
                    {row.eventCount.toLocaleString()}
                  </td>
                  <td className="px-4 py-2.5">
                    {row.triggerWorkflow ? (
                      <StatusBadge label={row.triggerWorkflow} />
                    ) : (
                      <span className="text-slate-600">manual</span>
                    )}
                  </td>
                  <td className="px-4 py-2.5 tabular-nums text-slate-400">
                    {row.sizeKb} KB
                  </td>
                </tr>
              ))
            )}
          </tbody>
        </table>
      </div>
    </div>
  );
}
