import { useEffect } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { AlertTriangle, ExternalLink, Globe, Loader2, RefreshCw, Upload, X } from "lucide-react";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";
import type { Thread } from "../api";
import { isActive } from "../format";
import { previewApi, previewKeys, usePreview, usePushForPreview } from "./api";
import { openExternal } from "@/lib/open";
import { builtLabel, canPush, isStale, shortSha, type PreviewStatus } from "./logic";

const chip = "inline-flex items-center gap-1 rounded-full border px-1.5 py-0.5 font-mono text-[10.5px] tabular";

function StateBits({ p }: { p: PreviewStatus }) {
  if (p.state === "ready") {
    const built = builtLabel(p.builtAt, new Date());
    return (
      <>
        <button className="inline-flex items-center gap-1 text-running hover:underline" onClick={() => openExternal(p.url)} disabled={!p.url} title={p.url ?? "No URL reported"}>
          <ExternalLink className="size-3" />Open preview
        </button>
        {built && <span title={p.sha ?? undefined}>built {built}{p.sha ? ` · ${shortSha(p.sha)}` : ""}</span>}
        {isStale(p) && (
          <span className="inline-flex items-center gap-1 text-needs" title="The preview was built from an older commit than the branch">
            <AlertTriangle className="size-3" />stale: older than the branch
          </span>
        )}
      </>
    );
  }
  if (p.state === "building") {
    return <span className="inline-flex items-center gap-1 text-running"><Loader2 className="size-3 animate-spin" />Building on Vercel…</span>;
  }
  if (p.state === "failed") {
    return (
      <>
        <span className="inline-flex items-center gap-1 text-failed"><X className="size-3" />Build failed</span>
        {p.logUrl && <button className="text-running hover:underline" onClick={() => openExternal(p.logUrl)}>View build log</button>}
      </>
    );
  }
  if (p.state === "not_pushed") return <span>Not on GitHub yet</span>;
  return <span>{p.reason ?? "No preview yet"}</span>;
}

/** Compact Vercel preview row for a thread in Review. Hidden for non-Vercel repos. */
export function PreviewRow({ thread }: { thread: Thread }) {
  const qc = useQueryClient();
  const { mutation: push, pushedAt } = usePushForPreview(thread.id);
  const preview = usePreview(thread.id, pushedAt);
  const p = preview.data;

  // Keep the list chips (cached statuses) in step with what this row fetched.
  useEffect(() => {
    if (p) qc.invalidateQueries({ queryKey: previewKeys.cached });
  }, [p, qc]);

  if (!p || !p.available) return null;
  const live = isActive(thread.state);
  const showReason = p.reason && p.state !== "none";
  return (
    <span className="inline-flex flex-wrap items-center gap-x-2 gap-y-1">
      <span className={cn(chip, "text-muted-foreground")}><Globe className="size-3" />Preview</span>
      <StateBits p={p} />
      {showReason && <span className="truncate text-faint" title={p.reason ?? undefined}>{p.reason}</span>}
      {canPush(p) && (
        <Button
          size="sm"
          variant="outline"
          className="h-6 px-2 text-[11px]"
          disabled={live || push.isPending}
          title={live ? "Wait for the agent to finish" : "git push -u origin " + thread.branch + " (no pull request)"}
          onClick={() => push.mutate()}
        >
          <Upload />{push.isPending ? "Pushing…" : p.pushed ? "Push new commits for a preview" : "Push branch for a preview"}
        </Button>
      )}
      <Button size="icon-sm" variant="ghost" className="size-6" title="Check the preview now" disabled={preview.isFetching}
        onClick={() => qc.fetchQuery({ queryKey: previewKeys.one(thread.id), queryFn: () => previewApi.status(thread.id, true) })}>
        <RefreshCw className={preview.isFetching ? "size-3 animate-spin" : "size-3"} />
      </Button>
    </span>
  );
}

/** Small "Preview ready" marker for a list row; reads cached status only. */
export function PreviewChip({ status }: { status: PreviewStatus | undefined }) {
  if (!status || status.state !== "ready" || !status.url) return null;
  const stale = isStale(status);
  return (
    <span title={stale ? "Preview ready, older than the branch" : "Preview ready"} className={cn(chip, stale ? "text-needs" : "text-done")}>
      <Globe className="size-3" />
    </span>
  );
}
