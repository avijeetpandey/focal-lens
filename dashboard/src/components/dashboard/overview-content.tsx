"use client";

import {
  Activity,
  Box,
  Layers,
  MonitorSmartphone,
  RefreshCw,
} from "lucide-react";
import { Card, CardContent, CardHeader, CardTitle, CardDescription } from "@/components/ui/card";
import { Skeleton } from "@/components/ui/skeleton";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "@/components/ui/tooltip";
import { useBatches, useStats, formatBytes, formatRelativeTime } from "@/lib/api";
import type { BatchMeta } from "@/lib/types";
import { SeverityBreakdownChart } from "./severity-breakdown-chart";
import { cn } from "@/lib/utils";

// ── KPI card ──────────────────────────────────────────────────────────────────

function StatCard({
  label,
  value,
  sub,
  icon: Icon,
  loading,
}: {
  label: string;
  value: string;
  sub?: string;
  icon: React.ElementType;
  loading?: boolean;
}) {
  return (
    <Card>
      <CardHeader className="flex flex-row items-center justify-between space-y-0 pb-1">
        <CardTitle className="text-xs font-medium text-muted-foreground uppercase tracking-wider">
          {label}
        </CardTitle>
        <Icon className="h-3.5 w-3.5 text-muted-foreground" aria-hidden="true" />
      </CardHeader>
      <CardContent className="pt-1">
        {loading ? (
          <Skeleton className="h-7 w-24" />
        ) : (
          <p className="text-2xl font-bold tabular-nums">{value}</p>
        )}
        {sub && (
          <p className="mt-0.5 text-xs text-muted-foreground">{sub}</p>
        )}
      </CardContent>
    </Card>
  );
}

// ── Flush reason badge ────────────────────────────────────────────────────────

function FlushReasonBadge({ reason }: { reason: string }) {
  const r = reason || "manual";
  const cls = r === "threshold"
    ? "bg-amber-500/10 text-amber-400 border-amber-500/20"
    : r === "crash"
    ? "bg-red-500/10 text-red-400 border-red-500/20"
    : "bg-secondary text-muted-foreground border-border";

  return (
    <span
      className={cn(
        "inline-flex items-center rounded-md border px-1.5 py-0.5 font-code text-[11px]",
        cls
      )}
    >
      {r}
    </span>
  );
}

// ── Recent batches table ──────────────────────────────────────────────────────

function RecentBatchesTable({ batches, loading }: { batches: BatchMeta[]; loading: boolean }) {
  if (loading) {
    return (
      <div className="space-y-2 p-4">
        {Array.from({ length: 5 }).map((_, i) => (
          <Skeleton key={i} className="h-8 w-full" />
        ))}
      </div>
    );
  }

  if (batches.length === 0) {
    return (
      <div className="flex flex-col items-center justify-center gap-2 py-12 text-center">
        <Layers className="h-8 w-8 text-muted-foreground/40" />
        <p className="text-sm font-medium text-muted-foreground">No flushes yet</p>
        <p className="max-w-xs text-xs text-muted-foreground/70">
          Integrate the SDK and call{" "}
          <code className="font-code rounded bg-muted px-1 py-0.5">flush_now()</code> to
          start seeing telemetry batches here.
        </p>
      </div>
    );
  }

  return (
    <div className="overflow-x-auto">
      <Table>
        <TableHeader>
          <TableRow>
            <TableHead>Batch ID</TableHead>
            <TableHead>Received</TableHead>
            <TableHead className="hidden sm:table-cell">Device</TableHead>
            <TableHead className="text-right">Events</TableHead>
            <TableHead className="hidden md:table-cell">Reason</TableHead>
            <TableHead className="hidden lg:table-cell text-right">Size</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {batches.map((b) => (
            <TableRow key={b.batch_id}>
              <TableCell>
                <Tooltip>
                  <TooltipTrigger asChild>
                    <span className="font-code cursor-default text-muted-foreground">
                      {b.batch_id.slice(0, 8)}…
                    </span>
                  </TooltipTrigger>
                  <TooltipContent>{b.batch_id}</TooltipContent>
                </Tooltip>
              </TableCell>
              <TableCell className="text-sm text-muted-foreground">
                {formatRelativeTime(b.received_at)}
              </TableCell>
              <TableCell className="hidden sm:table-cell">
                <Tooltip>
                  <TooltipTrigger asChild>
                    <span className="font-code cursor-default text-xs text-muted-foreground">
                      {b.device_id ? b.device_id.slice(0, 8) + "…" : "—"}
                    </span>
                  </TooltipTrigger>
                  <TooltipContent>{b.device_id || "unknown"}</TooltipContent>
                </Tooltip>
              </TableCell>
              <TableCell className="text-right tabular-nums">
                {b.event_count.toLocaleString()}
              </TableCell>
              <TableCell className="hidden md:table-cell">
                <FlushReasonBadge reason={b.flush_reason} />
              </TableCell>
              <TableCell className="hidden lg:table-cell text-right tabular-nums text-muted-foreground">
                {formatBytes(b.compressed_bytes)}
              </TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
    </div>
  );
}

// ── Page ──────────────────────────────────────────────────────────────────────

export function OverviewContent() {
  const { data: stats, isLoading: statsLoading, refetch: refetchStats } = useStats();
  const { data: batches = [], isLoading: batchesLoading, refetch: refetchBatches } = useBatches(20);

  function handleRefresh() {
    refetchStats();
    refetchBatches();
  }

  return (
    <div className="space-y-6 animate-fade-in">
      {/* Header */}
      <div className="flex items-start justify-between gap-4">
        <div>
          <h1 className="text-lg font-semibold tracking-tight">Overview</h1>
          <p className="mt-0.5 text-sm text-muted-foreground">
            Real-time telemetry across all active devices and sessions.
          </p>
        </div>
        <Button
          variant="outline"
          size="sm"
          onClick={handleRefresh}
          aria-label="Refresh dashboard"
        >
          <RefreshCw className="h-3.5 w-3.5" />
          Refresh
        </Button>
      </div>

      {/* KPI strip */}
      <section className="grid grid-cols-2 gap-3 sm:grid-cols-4" aria-label="Key metrics">
        <StatCard
          label="Total Events"
          value={statsLoading ? "—" : (stats?.total_events ?? 0).toLocaleString()}
          icon={Layers}
          loading={statsLoading}
        />
        <StatCard
          label="Total Batches"
          value={statsLoading ? "—" : (stats?.total_batches ?? 0).toLocaleString()}
          icon={Box}
          loading={statsLoading}
        />
        <StatCard
          label="Unique Devices"
          value={statsLoading ? "—" : (stats?.unique_device_count ?? 0).toLocaleString()}
          icon={MonitorSmartphone}
          loading={statsLoading}
        />
        <StatCard
          label="Wire Size"
          value={statsLoading ? "—" : formatBytes(stats?.total_compressed_bytes ?? 0)}
          sub="total gzip-compressed"
          icon={Activity}
          loading={statsLoading}
        />
      </section>

      {/* Content grid */}
      <section className="grid grid-cols-1 gap-4 lg:grid-cols-3">
        {/* Recent batches — takes 2/3 */}
        <Card className="lg:col-span-2">
          <CardHeader>
            <CardTitle>Recent Flushes</CardTitle>
            <CardDescription>
              Latest TelemetryBatch payloads received by the ingestion proxy.
            </CardDescription>
          </CardHeader>
          <RecentBatchesTable batches={batches} loading={batchesLoading} />
        </Card>

        {/* Flush reason chart — takes 1/3 */}
        <SeverityBreakdownChart batches={batches} loading={batchesLoading} />
      </section>
    </div>
  );
}
