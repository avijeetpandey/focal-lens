import { useQuery, useMutation, useQueryClient } from "@tanstack/react-query";
import type {
  BatchMeta,
  BatchEventsResponse,
  HealthResponse,
  ProxyStats,
  WorkflowBundle,
} from "./types";

// All requests are forwarded via Next.js rewrites: /api/proxy/* → proxy:8080/*
const BASE = "/api/proxy";

async function fetcher<T>(url: string, init?: RequestInit): Promise<T> {
  const res = await fetch(url, init);
  if (!res.ok) {
    const body = await res.text().catch(() => "");
    throw new Error(`${res.status} ${res.statusText}: ${body}`);
  }
  return res.json() as Promise<T>;
}

// ── Health ────────────────────────────────────────────────────────────────────

export function useHealth() {
  return useQuery<HealthResponse>({
    queryKey: ["health"],
    queryFn: () => fetcher<HealthResponse>(`${BASE}/v1/health`),
    refetchInterval: 30_000,
    retry: 1,
  });
}

// ── Stats ─────────────────────────────────────────────────────────────────────

export function useStats() {
  return useQuery<ProxyStats>({
    queryKey: ["stats"],
    queryFn: () => fetcher<ProxyStats>(`${BASE}/v1/stats`),
    refetchInterval: 15_000,
  });
}

// ── Batches ───────────────────────────────────────────────────────────────────

export function useBatches(limit = 50) {
  return useQuery<BatchMeta[]>({
    queryKey: ["batches", limit],
    queryFn: () => fetcher<BatchMeta[]>(`${BASE}/v1/batches?limit=${limit}`),
    refetchInterval: 10_000,
  });
}

export function useBatchEvents(batchId: string | null) {
  return useQuery<BatchEventsResponse>({
    queryKey: ["batch-events", batchId],
    queryFn: () =>
      fetcher<BatchEventsResponse>(`${BASE}/v1/batches/${batchId}/events`),
    enabled: batchId != null,
  });
}

// ── Workflow bundle ───────────────────────────────────────────────────────────

export function useWorkflowBundle(appId = "default") {
  return useQuery<WorkflowBundle | null>({
    queryKey: ["workflow-bundle", appId],
    queryFn: async () => {
      const res = await fetch(`${BASE}/v1/workflows/${appId}`);
      if (res.status === 404) return null;
      if (!res.ok) throw new Error(`${res.status} ${res.statusText}`);
      const etag = res.headers.get("etag")?.replace(/"/g, "") ?? undefined;
      const bundle = (await res.json()) as WorkflowBundle;
      return { ...bundle, etag };
    },
    refetchInterval: 30_000,
    retry: false,
  });
}

export function usePutWorkflowBundle(appId = "default") {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (bundleJson: string) =>
      fetcher<{ status: string; etag: string }>(`${BASE}/v1/workflows/${appId}`, {
        method: "PUT",
        headers: { "Content-Type": "application/json" },
        body: bundleJson,
      }),
    onSuccess: () => {
      qc.invalidateQueries({ queryKey: ["workflow-bundle", appId] });
    },
  });
}

// ── Formatting helpers ────────────────────────────────────────────────────────

export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

export function formatRelativeTime(isoString: string): string {
  const diff = Date.now() - new Date(isoString).getTime();
  const secs = Math.floor(diff / 1000);
  if (secs < 60) return `${secs}s ago`;
  const mins = Math.floor(secs / 60);
  if (mins < 60) return `${mins}m ago`;
  const hrs = Math.floor(mins / 60);
  if (hrs < 24) return `${hrs}h ago`;
  return new Date(isoString).toLocaleDateString();
}
