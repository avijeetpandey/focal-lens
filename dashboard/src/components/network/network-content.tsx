"use client";

import { useState } from "react";
import { Globe, RefreshCw, Search } from "lucide-react";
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
import { useBatches, useBatchEvents } from "@/lib/api";
import { HTTP_METHOD_COLORS, type BatchEvent } from "@/lib/types";
import { cn } from "@/lib/utils";

const HTTP_METHODS = ["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"];

function MethodBadge({ method }: { method: string }) {
  const cls =
    HTTP_METHOD_COLORS[method.toUpperCase()] ??
    "bg-secondary text-muted-foreground border-border";
  return (
    <span
      className={cn(
        "inline-flex items-center rounded-md border px-1.5 py-0.5 font-code text-[11px]",
        cls
      )}
    >
      {method.toUpperCase()}
    </span>
  );
}

function StatusBadge({ status }: { status: number }) {
  const cls =
    status < 300
      ? "bg-green-500/10 text-green-400 border-green-500/20"
      : status < 400
      ? "bg-blue-500/10 text-blue-400 border-blue-500/20"
      : status < 500
      ? "bg-amber-500/10 text-amber-400 border-amber-500/20"
      : "bg-red-500/10 text-red-400 border-red-500/20";
  return (
    <span
      className={cn(
        "inline-flex items-center rounded-md border px-1.5 py-0.5 font-code text-[11px]",
        cls
      )}
    >
      {status}
    </span>
  );
}

function extractNetworkEvents(events: BatchEvent[]) {
  return events
    .filter((e) => e.kind === "network")
    .map((e) => {
      const ex = e.extra as Record<string, unknown>;
      return {
        event_id: e.event_id,
        sequence_number: e.sequence_number,
        method: String(ex.method ?? "GET"),
        url: String(ex.url ?? ""),
        status: Number(ex.status_code ?? ex.status ?? 0),
        duration_ms: Number(ex.duration_ms ?? ex.latency_ms ?? 0),
        request_bytes: Number(ex.request_bytes ?? 0),
        response_bytes: Number(ex.response_bytes ?? 0),
      };
    });
}

export function NetworkContent() {
  const [selectedBatchId, setSelectedBatchId] = useState<string | null>(null);
  const [methodFilter, setMethodFilter] = useState<string>("all");
  const [search, setSearch] = useState("");

  const { data: batches = [], isLoading: batchesLoading, refetch } = useBatches(50);
  const { data: eventsResp, isLoading: eventsLoading } = useBatchEvents(selectedBatchId);

  const networkEvents = extractNetworkEvents(eventsResp?.events ?? []);

  const filtered = networkEvents.filter((e) => {
    if (methodFilter !== "all" && e.method.toUpperCase() !== methodFilter) return false;
    if (search && !e.url.toLowerCase().includes(search.toLowerCase())) return false;
    return true;
  });

  return (
    <div className="space-y-6 animate-fade-in">
      {/* Header */}
      <div className="flex items-start justify-between gap-4">
        <div>
          <h1 className="text-lg font-semibold tracking-tight">Network</h1>
          <p className="mt-0.5 text-sm text-muted-foreground">
            HTTP requests captured in telemetry batches.
          </p>
        </div>
        <Button
          variant="outline"
          size="sm"
          onClick={() => refetch()}
          aria-label="Refresh"
        >
          <RefreshCw className="h-3.5 w-3.5" />
          Refresh
        </Button>
      </div>

      {/* Batch selector */}
      <Card>
        <CardHeader className="pb-3">
          <CardTitle className="text-sm font-medium">Select Batch</CardTitle>
          <CardDescription>Choose a flush batch to inspect its network events.</CardDescription>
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
                      {b.event_count} events
                    </span>
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </CardContent>
      </Card>

      {/* Table */}
      <Card>
        <CardHeader>
          <div className="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
            <div>
              <CardTitle>Requests</CardTitle>
              <CardDescription>
                {selectedBatchId
                  ? `${filtered.length} of ${networkEvents.length} network events`
                  : "Select a batch above."}
              </CardDescription>
            </div>
            {selectedBatchId && (
              <div className="flex gap-2">
                <div className="relative">
                  <Search className="absolute left-2 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-muted-foreground" />
                  <Input
                    placeholder="Filter URL…"
                    value={search}
                    onChange={(e) => setSearch(e.target.value)}
                    className="h-8 w-40 pl-7 text-xs"
                  />
                </div>
                <Select value={methodFilter} onValueChange={setMethodFilter}>
                  <SelectTrigger className="h-8 w-28 text-xs">
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem value="all">All methods</SelectItem>
                    {HTTP_METHODS.map((m) => (
                      <SelectItem key={m} value={m}>
                        {m}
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
              <Globe className="h-8 w-8 text-muted-foreground/40" />
              <p className="text-sm font-medium text-muted-foreground">No batch selected</p>
              <p className="text-xs text-muted-foreground/70">
                Pick a flush batch above to see network requests.
              </p>
            </div>
          ) : eventsLoading ? (
            <div className="space-y-2 p-4">
              {Array.from({ length: 6 }).map((_, i) => (
                <Skeleton key={i} className="h-8 w-full" />
              ))}
            </div>
          ) : filtered.length === 0 ? (
            <div className="flex flex-col items-center justify-center gap-2 py-16 text-center">
              <Globe className="h-8 w-8 text-muted-foreground/40" />
              <p className="text-sm font-medium text-muted-foreground">
                {networkEvents.length === 0
                  ? "No network events in this batch"
                  : "No matching requests"}
              </p>
              {networkEvents.length > 0 && (
                <p className="text-xs text-muted-foreground/70">
                  Adjust the method filter or URL search.
                </p>
              )}
            </div>
          ) : (
            <div className="overflow-x-auto">
              <Table>
                <TableHeader>
                  <TableRow>
                    <TableHead className="w-8 text-right">#</TableHead>
                    <TableHead>Method</TableHead>
                    <TableHead>URL</TableHead>
                    <TableHead className="hidden sm:table-cell text-right">Status</TableHead>
                    <TableHead className="hidden md:table-cell text-right">Duration</TableHead>
                    <TableHead className="hidden lg:table-cell text-right">↑ / ↓</TableHead>
                  </TableRow>
                </TableHeader>
                <TableBody>
                  {filtered.map((e) => (
                    <TableRow key={e.event_id}>
                      <TableCell className="text-right tabular-nums text-muted-foreground text-xs">
                        {e.sequence_number}
                      </TableCell>
                      <TableCell>
                        <MethodBadge method={e.method} />
                      </TableCell>
                      <TableCell className="max-w-xs truncate font-code text-xs text-muted-foreground">
                        {e.url || <span className="italic opacity-50">—</span>}
                      </TableCell>
                      <TableCell className="hidden sm:table-cell text-right">
                        {e.status > 0 ? (
                          <StatusBadge status={e.status} />
                        ) : (
                          <span className="text-muted-foreground/50">—</span>
                        )}
                      </TableCell>
                      <TableCell className="hidden md:table-cell text-right tabular-nums text-sm text-muted-foreground">
                        {e.duration_ms > 0 ? `${e.duration_ms} ms` : "—"}
                      </TableCell>
                      <TableCell className="hidden lg:table-cell text-right tabular-nums text-xs text-muted-foreground">
                        {e.request_bytes > 0 || e.response_bytes > 0
                          ? `${e.request_bytes}B / ${e.response_bytes}B`
                          : "—"}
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
