"use client";

import { useState } from "react";
import { GitBranch, RefreshCw, Save, AlertCircle } from "lucide-react";
import {
  Card,
  CardContent,
  CardHeader,
  CardTitle,
  CardDescription,
} from "@/components/ui/card";
import { Skeleton } from "@/components/ui/skeleton";
import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";
import { useWorkflowBundle, usePutWorkflowBundle } from "@/lib/api";
import type { Workflow } from "@/lib/types";

// ── Workflow card ──────────────────────────────────────────────────────────────

function WorkflowCard({ wf }: { wf: Workflow }) {
  return (
    <div className="rounded-lg border border-border bg-card p-4 space-y-2 hover:border-border/80 transition-colors">
      <div className="flex items-start justify-between gap-2">
        <div className="min-w-0">
          <p className="truncate text-sm font-medium">{wf.name || wf.workflow_id}</p>
          {wf.description && (
            <p className="mt-0.5 truncate text-xs text-muted-foreground">{wf.description}</p>
          )}
        </div>
        <Badge variant={wf.enabled ? "default" : "secondary"} className="shrink-0 text-[10px]">
          {wf.enabled ? "enabled" : "disabled"}
        </Badge>
      </div>
      <div className="flex flex-wrap gap-2 text-xs text-muted-foreground">
        <span className="font-code">
          id: {wf.workflow_id.slice(0, 12)}{wf.workflow_id.length > 12 ? "…" : ""}
        </span>
        <span>priority: {wf.priority}</span>
        {wf.trigger?.conditions && (
          <span>{wf.trigger.conditions.length} condition{wf.trigger.conditions.length !== 1 ? "s" : ""}</span>
        )}
        <span>{wf.action ? 1 : 0} action</span>
      </div>
    </div>
  );
}

// ── JSON editor ────────────────────────────────────────────────────────────────

function JsonEditor({
  value,
  onChange,
  error,
}: {
  value: string;
  onChange: (v: string) => void;
  error?: string;
}) {
  return (
    <div className="space-y-1.5">
      <textarea
        value={value}
        onChange={(e) => onChange(e.target.value)}
        rows={22}
        spellCheck={false}
        className="w-full rounded-md border border-input bg-background p-3 font-code text-xs leading-relaxed text-foreground outline-none resize-none focus:border-ring focus:ring-1 focus:ring-ring"
      />
      {error && (
        <div className="flex items-center gap-1.5 text-xs text-destructive">
          <AlertCircle className="h-3.5 w-3.5 shrink-0" />
          {error}
        </div>
      )}
    </div>
  );
}

// ── Page ───────────────────────────────────────────────────────────────────────

export function WorkflowsContent() {
  const [appId] = useState("default");
  const [editorJson, setEditorJson] = useState<string | null>(null);
  const [parseError, setParseError] = useState<string | undefined>();
  const [showEditor, setShowEditor] = useState(false);

  const { data: bundle, isLoading, refetch } = useWorkflowBundle(appId);
  const { mutate: putBundle, isPending: saving, isSuccess: saved, isError: saveError } =
    usePutWorkflowBundle(appId);

  function handleOpenEditor() {
    const json = bundle ? JSON.stringify(bundle, null, 2) : JSON.stringify(
      { bundle_id: "", version: 1, workflows: [], checksum_sha256: "" },
      null,
      2
    );
    setEditorJson(json);
    setParseError(undefined);
    setShowEditor(true);
  }

  function handleSave() {
    if (!editorJson) return;
    try {
      JSON.parse(editorJson);
    } catch (e) {
      setParseError((e as Error).message);
      return;
    }
    setParseError(undefined);
    putBundle(editorJson, {
      onSuccess: () => setShowEditor(false),
    });
  }

  const workflows: Workflow[] = bundle?.workflows ?? [];

  return (
    <div className="space-y-6 animate-fade-in">
      {/* Header */}
      <div className="flex items-start justify-between gap-4">
        <div>
          <h1 className="text-lg font-semibold tracking-tight">Workflows</h1>
          <p className="mt-0.5 text-sm text-muted-foreground">
            Manage workflow bundles pushed to connected devices.
          </p>
        </div>
        <div className="flex gap-2">
          <Button
            variant="outline"
            size="sm"
            onClick={() => refetch()}
            aria-label="Refresh"
          >
            <RefreshCw className="h-3.5 w-3.5" />
            Refresh
          </Button>
          <Button size="sm" onClick={handleOpenEditor}>
            Edit Bundle
          </Button>
        </div>
      </div>

      {/* Bundle meta */}
      {!isLoading && bundle && (
        <Card>
          <CardHeader className="pb-2">
            <CardTitle className="text-sm font-medium">Bundle Info</CardTitle>
          </CardHeader>
          <CardContent>
            <dl className="grid grid-cols-2 gap-x-8 gap-y-1 text-xs sm:grid-cols-4">
              <div>
                <dt className="text-muted-foreground">Bundle ID</dt>
                <dd className="font-code mt-0.5 truncate">{bundle.bundle_id || "—"}</dd>
              </div>
              <div>
                <dt className="text-muted-foreground">Version</dt>
                <dd className="tabular-nums mt-0.5">{bundle.version}</dd>
              </div>
              <div>
                <dt className="text-muted-foreground">Workflows</dt>
                <dd className="tabular-nums mt-0.5">{workflows.length}</dd>
              </div>
              <div>
                <dt className="text-muted-foreground">ETag</dt>
                <dd className="font-code mt-0.5 truncate">{bundle.etag || "—"}</dd>
              </div>
            </dl>
          </CardContent>
        </Card>
      )}

      {/* Editor */}
      {showEditor && (
        <Card>
          <CardHeader>
            <div className="flex items-center justify-between gap-4">
              <div>
                <CardTitle>Edit Bundle JSON</CardTitle>
                <CardDescription>
                  Paste or edit the workflow bundle JSON, then save to push it to the proxy.
                </CardDescription>
              </div>
              <div className="flex gap-2">
                <Button
                  variant="outline"
                  size="sm"
                  onClick={() => setShowEditor(false)}
                >
                  Cancel
                </Button>
                <Button size="sm" onClick={handleSave} disabled={saving}>
                  <Save className="h-3.5 w-3.5" />
                  {saving ? "Saving…" : "Save"}
                </Button>
              </div>
            </div>
          </CardHeader>
          <CardContent>
            {saveError && (
              <div className="mb-3 flex items-center gap-1.5 rounded-md border border-destructive/30 bg-destructive/10 px-3 py-2 text-xs text-destructive">
                <AlertCircle className="h-3.5 w-3.5 shrink-0" />
                Failed to save bundle — check proxy connectivity.
              </div>
            )}
            {saved && (
              <div className="mb-3 rounded-md border border-green-500/30 bg-green-500/10 px-3 py-2 text-xs text-green-400">
                Bundle saved successfully.
              </div>
            )}
            <JsonEditor
              value={editorJson ?? ""}
              onChange={(v) => {
                setEditorJson(v);
                setParseError(undefined);
              }}
              error={parseError}
            />
          </CardContent>
        </Card>
      )}

      {/* Workflow list */}
      <Card>
        <CardHeader>
          <CardTitle>Workflows</CardTitle>
          <CardDescription>
            {isLoading
              ? "Loading…"
              : bundle == null
              ? "No bundle stored — click Edit Bundle to create one."
              : `${workflows.length} workflow${workflows.length !== 1 ? "s" : ""} in the active bundle.`}
          </CardDescription>
        </CardHeader>
        <CardContent>
          {isLoading ? (
            <div className="space-y-3">
              {Array.from({ length: 3 }).map((_, i) => (
                <Skeleton key={i} className="h-20 w-full rounded-lg" />
              ))}
            </div>
          ) : workflows.length === 0 ? (
            <div className="flex flex-col items-center justify-center gap-2 py-12 text-center">
              <GitBranch className="h-8 w-8 text-muted-foreground/40" />
              <p className="text-sm font-medium text-muted-foreground">No workflows defined</p>
              <p className="text-xs text-muted-foreground/70">
                Edit the bundle JSON to add workflows.
              </p>
            </div>
          ) : (
            <div className="space-y-3">
              {workflows.map((wf) => (
                <WorkflowCard key={wf.workflow_id} wf={wf} />
              ))}
            </div>
          )}
        </CardContent>
      </Card>
    </div>
  );
}
