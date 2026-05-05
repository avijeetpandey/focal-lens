"use client";

import { RefreshCw, CheckCircle2, XCircle, Server, HardDrive, Activity } from "lucide-react";
import {
  Card,
  CardContent,
  CardHeader,
  CardTitle,
  CardDescription,
} from "@/components/ui/card";
import { Skeleton } from "@/components/ui/skeleton";
import { Button } from "@/components/ui/button";
import { useHealth, useStats, formatBytes } from "@/lib/api";
import { cn } from "@/lib/utils";

function Row({ label, value }: { label: string; value: React.ReactNode }) {
  return (
    <div className="flex items-center justify-between gap-4 py-2.5 text-sm border-b border-border last:border-b-0">
      <span className="text-muted-foreground">{label}</span>
      <span className="text-right font-code text-xs">{value}</span>
    </div>
  );
}

export function SettingsContent() {
  const {
    data: health,
    isLoading: healthLoading,
    refetch: refetchHealth,
    error: healthError,
  } = useHealth();
  const {
    data: stats,
    isLoading: statsLoading,
    refetch: refetchStats,
  } = useStats();

  function handleRefresh() {
    refetchHealth();
    refetchStats();
  }

  const isHealthy = health?.status === "ok";
  const proxyUnreachable = !healthLoading && !!healthError;

  return (
    <div className="space-y-6 animate-fade-in">
      {/* Header */}
      <div className="flex items-start justify-between gap-4">
        <div>
          <h1 className="text-lg font-semibold tracking-tight">Settings</h1>
          <p className="mt-0.5 text-sm text-muted-foreground">
            Proxy status, storage metrics, and connection details.
          </p>
        </div>
        <Button
          variant="outline"
          size="sm"
          onClick={handleRefresh}
          aria-label="Refresh"
        >
          <RefreshCw className="h-3.5 w-3.5" />
          Refresh
        </Button>
      </div>

      {/* Health */}
      <Card>
        <CardHeader>
          <div className="flex items-center gap-2">
            <Server className="h-4 w-4 text-muted-foreground" />
            <CardTitle>Proxy Health</CardTitle>
          </div>
          <CardDescription>
            Connection status of the focal-proxy ingestion server.
          </CardDescription>
        </CardHeader>
        <CardContent>
          {healthLoading ? (
            <div className="space-y-2">
              <Skeleton className="h-5 w-32" />
              <Skeleton className="h-4 w-48" />
            </div>
          ) : proxyUnreachable ? (
            <div className="flex items-center gap-2 text-destructive">
              <XCircle className="h-4 w-4 shrink-0" />
              <div>
                <p className="text-sm font-medium">Unreachable</p>
                <p className="text-xs text-muted-foreground mt-0.5">
                  Cannot connect to proxy. Make sure it is running on{" "}
                  <code className="font-code rounded bg-muted px-1 py-0.5">localhost:8080</code>.
                </p>
              </div>
            </div>
          ) : (
            <div
              className={cn(
                "flex items-center gap-2",
                isHealthy ? "text-green-400" : "text-amber-400"
              )}
            >
              {isHealthy ? (
                <CheckCircle2 className="h-4 w-4 shrink-0" />
              ) : (
                <XCircle className="h-4 w-4 shrink-0" />
              )}
              <div>
                <p className="text-sm font-medium">
                  {isHealthy ? "Healthy" : "Degraded"}
                </p>
                {health?.version && (
                  <p className="text-xs text-muted-foreground mt-0.5">
                    focal-proxy v{health.version}
                  </p>
                )}
              </div>
            </div>
          )}
        </CardContent>
      </Card>

      {/* Storage stats */}
      <Card>
        <CardHeader>
          <div className="flex items-center gap-2">
            <HardDrive className="h-4 w-4 text-muted-foreground" />
            <CardTitle>Storage</CardTitle>
          </div>
          <CardDescription>Aggregated metrics from the proxy storage backend.</CardDescription>
        </CardHeader>
        <CardContent className="p-0 px-6">
          {statsLoading ? (
            <div className="space-y-2 py-4">
              {Array.from({ length: 4 }).map((_, i) => (
                <Skeleton key={i} className="h-5 w-full" />
              ))}
            </div>
          ) : !stats ? (
            <p className="py-4 text-xs text-muted-foreground">
              Stats unavailable — proxy may be offline.
            </p>
          ) : (
            <div className="divide-y divide-border">
              <Row
                label="Total Batches"
                value={stats.total_batches.toLocaleString()}
              />
              <Row
                label="Total Events"
                value={stats.total_events.toLocaleString()}
              />
              <Row
                label="Unique Devices"
                value={stats.unique_device_count.toLocaleString()}
              />
              <Row
                label="Compressed Size"
                value={formatBytes(stats.total_compressed_bytes)}
              />
            </div>
          )}
        </CardContent>
      </Card>

      {/* Connection */}
      <Card>
        <CardHeader>
          <div className="flex items-center gap-2">
            <Activity className="h-4 w-4 text-muted-foreground" />
            <CardTitle>Connection</CardTitle>
          </div>
          <CardDescription>Proxy endpoint configuration for SDK and dashboard.</CardDescription>
        </CardHeader>
        <CardContent className="p-0 px-6">
          <div className="divide-y divide-border">
            <Row
              label="Proxy base URL"
              value={
                <code className="font-code rounded bg-muted px-1.5 py-0.5 text-foreground">
                  http://localhost:8080
                </code>
              }
            />
            <Row
              label="Flush endpoint"
              value={
                <code className="font-code rounded bg-muted px-1.5 py-0.5 text-foreground">
                  POST /v1/flush
                </code>
              }
            />
            <Row
              label="Workflow endpoint"
              value={
                <code className="font-code rounded bg-muted px-1.5 py-0.5 text-foreground">
                  GET /v1/workflows/:app_id
                </code>
              }
            />
            <Row
              label="Dashboard proxy path"
              value={
                <code className="font-code rounded bg-muted px-1.5 py-0.5 text-foreground">
                  /api/proxy/*
                </code>
              }
            />
          </div>
        </CardContent>
      </Card>
    </div>
  );
}
