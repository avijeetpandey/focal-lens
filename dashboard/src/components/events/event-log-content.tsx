"use client";

import { useState } from "react";
import { Search, FileText, RefreshCw } from "lucide-react";
import {
  Card,
  CardContent,
  CardHeader,
  CardTitle,
  CardDescription,
} from "@/components/ui/card";
import { Skeleton } from "@/components/ui/skeleton";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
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
import { useBatches, useBatchEvents, formatRelativeTime } from "@/lib/api";
import { SEVERITY_BG, type BatchEvent, type SeverityLevel } from "@/lib/types";
import { cn } from "@/lib/utils";

const ALL_SEVERITIES: SeverityLevel[] = [
  "trace",
  "debug",
  "info",
  "warn",
  "error",
  "fatal",
];

function SeverityBadge({ level }: { level: SeverityLevel }) {
  return (
    <span
      className={cn(
        "inline-flex items-center rounded-md border px-1.5 py-0.5 font-code text-[11px]",
        SEVERITY_BG[level] ?? "bg-secondary text-muted-foreground border-border"
      )}
    >
      {level}
    </span>
  );
}

function KindBadge({ kind }: { kind: string }) {
  return (
    <span className="inline-flex items-center rounded-md border border-border bg-secondary px-1.5 py-0.5 font-code text-[11px] text-muted-foreground">
      {kind}
    </span>
  );
}

export function EventLogContent() {
  const [selectedBatchId, setSelectedBatchId] = useState<string | null>(null);
  const [severityFilter, setSeverityFilter] = useState<string>("all");
  const [search, setSearch] = useState("");

  const { data: batches = [], isLoading: batchesLoading, refetch } = useBatches(50);
  const { data: eventsResp, isLoading: eventsLoading } = useBatchEvents(selectedBatchId);

  const events: BatchEvent[] = eventsResp?.events ?? [];

  const filtered = events.filter((e) => {
    if (severityFilter !== "all" && e.severity !== severityFilter) return false;
    if (search) {
      const q = search.toLowerCase();
      if (
        !e.message.toLowerCase().includes(q) &&
        !e.event_id.toLowerCase().includes(q) &&
        !e.kind.toLowerCase().includes(q)
      )
        return false;
    }
    return true;
  });

  return (
    <div className="space-y-6 animate-fade-in">
      {/* Header */}
      <div className="flex items-start justify-between gap-4">
        <div>
          <h1 className="text-lg font-semibold tracking-tight">Event Log</h1>
          <p className="mt-0.5 text-sm text-muted-foreground">
            Inspect individual telemetry events from any flush batch.
          </p>
        </div>
        <Button
          variant="outline"
          size="sm"
          onClick={() => refetch()}
          aria-label="Refresh batches"
        >
          <RefreshCw className="h-3.5 w-3.5" />
          Refresh
        </Button>
      </div>

      {/* Batch selector */}
      <Card>
        <CardHeader className="pb-3">
          <CardTitle className="text-sm font-medium">Select Batch</CardTitle>
          <CardDescription>Choose a flush batch to inspect its events.</CardDescription>
        </CardHeader>
        <CardContent>
          {batchesLoading ? (
            <Skeleton className="h-8 w-64" />
          ) : batches.length === 0 ? (
            <p className="text-xs text-muted-foreground">
              No batches available — connect a device and flush telemetry first.
            </p>
          ) : (
            <Select
              value={selectedBatchId ?? ""}
              onValueChange={(v) => setSelectedBatchId(v || null)}
            >
              <SelectTrigger className="w-full max-w-sm">
                <SelectValue placeholder="Select a batch…" />
              </SelectTrigger>
              <SelectContent>
                {batches.map((b) => (
                  <SelectItem key={b.batch_id} value={b.batch_id}>
                    <span className="font-code text-xs">{b.batch_id.slice(0, 8)}…</span>
                    <span className="ml-2 text-muted-foreground">
                      {b.event_count} events · {formatRelativeTime(b.received_at)}
                    </span>
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </CardContent>
      </Card>

      {/* Filters + table */}
      <Card>
        <CardHeader>
          <div className="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
            <div>
              <CardTitle>Events</CardTitle>
              <CardDescription>
                {selectedBatchId
                  ? `${filtered.length} of ${events.length} events`
                  : "Select a batch above to view events."}
              </CardDescription>
            </div>
            {selectedBatchId && (
              <div className="flex gap-2">
                <div className="relative">
                  <Search className="absolute left-2 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-muted-foreground" />
                  <Input
                    placeholder="Search…"
                    value={search}
                    onChange={(e) => setSearch(e.target.value)}
                    className="h-8 w-40 pl-7 text-xs"
                  />
                </div>
                <Select value={severityFilter} onValueChange={setSeverityFilter}>
                  <SelectTrigger className="h-8 w-28 text-xs">
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem value="all">All levels</SelectItem>
                    {ALL_SEVERITIES.map((s) => (
                      <SelectItem key={s} value={s}>
                        {s}
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
              </div>
            )}
          </div>
        </CardHeader>
        <CardContent className="p-0">
          {!selectedBatchId ? (
            <div className="flex flex-col items-center justify-center gap-2 py-16 text-center">
              <FileText className="h-8 w-8 text-muted-foreground/40" />
              <p className="text-sm font-medium text-muted-foreground">No batch selected</p>
              <p className="text-xs text-muted-foreground/70">
                Pick a flush batch above to browse its events.
              </p>
            </div>
          ) : eventsLoading ? (
            <div className="space-y-2 p-4">
              {Array.from({ length: 8 }).map((_, i) => (
                <Skeleton key={i} className="h-8 w-full" />
              ))}
            </div>
          ) : filtered.length === 0 ? (
            <div className="flex flex-col items-center justify-center gap-2 py-16 text-center">
              <Search className="h-8 w-8 text-muted-foreground/40" />
              <p className="text-sm font-medium text-muted-foreground">No matching events</p>
              <p className="text-xs text-muted-foreground/70">
                Try adjusting your search or severity filter.
              </p>
            </div>
          ) : (
            <div className="overflow-x-auto">
              <Table>
                <TableHeader>
                  <TableRow>
                    <TableHead className="w-8 text-right">#</TableHead>
                    <TableHead>Event ID</TableHead>
                    <TableHead>Severity</TableHead>
                    <TableHead className="hidden sm:table-cell">Kind</TableHead>
                    <TableHead>Message</TableHead>
                  </TableRow>
                </TableHeader>
                <TableBody>
                  {filtered.map((e) => (
                    <TableRow key={e.event_id}>
                      <TableCell className="text-right tabular-nums text-muted-foreground text-xs">
                        {e.sequence_number}
                      </TableCell>
                      <TableCell>
                        <Tooltip>
                          <TooltipTrigger asChild>
                            <span className="font-code cursor-default text-muted-foreground text-xs">
                              {e.event_id.slice(0, 8)}…
                            </span>
                          </TooltipTrigger>
                          <TooltipContent>{e.event_id}</TooltipContent>
                        </Tooltip>
                      </TableCell>
                      <TableCell>
                        <SeverityBadge level={e.severity} />
                      </TableCell>
                      <TableCell className="hidden sm:table-cell">
                        <KindBadge kind={e.kind} />
                      </TableCell>
                      <TableCell className="max-w-xs truncate text-sm">
                        {e.message || <span className="text-muted-foreground/50 italic">—</span>}
                      </TableCell>
                    </TableRow>
                  ))}
                </TableBody>
              </Table>
            </div>
          )}
        </CardContent>
      </Card>
    </div>
  );
}
