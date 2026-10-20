import { useQueryClient } from "@tanstack/react-query";
import { ExternalLink, RefreshCw } from "lucide-react";
import { useNavigate } from "react-router";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import { SETTING_KEYS } from "@/lib/bindings";
import { errorMessage } from "@/lib/ipc";
import { useSetSetting, useSettingState } from "@/lib/settings";
import { formatWhen } from "../watcher";
import { ciWatchKeys, useCiWatchCheckNow, useCiWatchStatus, type CheckView, type RepoResult, type SentFailure } from "./api";
import { plural } from "@/lib/format";
import { openExternal } from "@/lib/open";

function SentRow({ f }: { f: SentFailure }) {
  const navigate = useNavigate();
  return (
    <li className="flex flex-wrap items-center gap-x-3 gap-y-1 py-2 text-[12.5px]">
      <button type="button" onClick={() => openExternal(f.url)} className="inline-flex items-center gap-1 hover:underline" title={f.url}>
        <span className="font-mono text-[12px]">{f.dossierRepo}</span>
        <span className="text-muted-foreground">
          {f.workflow} on {f.branch}
        </span>
        <ExternalLink className="size-3 text-muted-foreground" />
      </button>
      <span className="text-[11.5px] text-faint">{formatWhen(f.sentAt)}</span>
      {f.threadId ? (
        <button type="button" className="ml-auto text-[11.5px] text-running hover:underline" onClick={() => navigate(`/agents/${f.threadId}`)}>
          Open “{f.threadTitle ?? "CI"}”
        </button>
      ) : (
        <span className="ml-auto text-[11.5px] text-faint">Thread removed</span>
      )}
    </li>
  );
}

/** Repositories with something to say in the last check that were not sent (waiting, errors, first check). */
function RepoNote({ r }: { r: RepoResult }) {
  if (r.error) {
    return <p className="text-[11.5px] text-failed">{`${r.dossierRepo}: ${r.error}`}</p>;
  }
  if (r.baselined > 0) {
    return (
      <p className="text-[11.5px] text-muted-foreground">
        {`${r.dossierRepo}: first check, so ${plural(r.baselined, "existing failure was", "existing failures were")} marked as seen and not sent.`}
      </p>
    );
  }
  if (!r.sent && r.delivery) {
    return <p className="text-[11.5px] text-muted-foreground">{`${r.dossierRepo}: ${r.delivery}`}</p>;
  }
  return null;
}

function LastCheck({ check }: { check: CheckView }) {
  if (check.status !== "ok") {
    const why = check.status === "network" ? "the network dropped; it runs again once Dossier is back online" : check.error;
    return (
      <p className="text-[12px] text-failed">
        The check at {formatWhen(check.finishedAt)} did not finish: {why}
      </p>
    );
  }
  const notes = check.summary.repos.filter((r) => r.error || r.baselined > 0 || (!r.sent && r.delivery));
  return notes.length > 0 ? (
    <div className="space-y-1">
      {notes.map((r) => (
        <RepoNote key={r.repoId} r={r} />
      ))}
    </div>
  ) : null;
}

/** Settings → CI failures. */
export function CiWatchSettings() {
  const qc = useQueryClient();
  const status = useCiWatchStatus();
  const check = useCiWatchCheckNow();
  const { value: enabled, ready } = useSettingState<boolean>(SETTING_KEYS.agentsCiWatchEnabled, true);
  const setEnabled = useSetSetting<boolean>(SETTING_KEYS.agentsCiWatchEnabled);
  const s = status.data;
  const busy = check.isPending || !!s?.running;
  const last = s?.lastCheck ?? null;

  const toggle = (on: boolean) =>
    setEnabled.mutate(on, {
      onSuccess: () => qc.invalidateQueries({ queryKey: ciWatchKeys.all }),
      onError: (e) => toast.error(errorMessage(e)),
    });

  return (
    <div className="space-y-3">
      <p className="text-[12px] leading-relaxed text-muted-foreground">
        Every 15 minutes Dossier asks GitHub, through the signed-in gh CLI, for the recent workflow runs of each repository
        registered here. A run that failed in the last 48 hours on the default branch or on a Dependabot branch, and has not
        been fixed by a later passing run, goes with its failed log to the repository’s CI thread. The agent finds the cause
        and commits a fix on its own branch, or says plainly when the problem is not in the code; it never pushes, merges or
        re-runs workflows. Failures on agent branches stay with their own threads. The first check of each repository only
        marks the failures already there as seen, so old ones are not sent.
      </p>
      <div className="flex flex-wrap items-center gap-3 text-[12.5px]">
        <label className="flex items-center gap-2">
          <Switch checked={ready && enabled} onCheckedChange={toggle} disabled={!ready || setEnabled.isPending} />
          Send CI failures to agents
        </label>
        <span className="text-faint">
          {last ? `Last check ${formatWhen(last.finishedAt)} · ${plural(last.summary.reposChecked, "repository", "repositories")}` : "Not checked yet"}
        </span>
        <Button size="sm" variant="outline" className="ml-auto" disabled={busy || !enabled} onClick={() => check.mutate()}>
          <RefreshCw className={busy ? "animate-spin" : undefined} /> {busy ? "Checking…" : "Check now"}
        </Button>
      </div>
      {last && <LastCheck check={last} />}
      {status.isLoading && <p className="text-[12.5px] text-muted-foreground">Loading…</p>}
      {s && s.recent.length === 0 && <p className="text-[12.5px] text-muted-foreground">No failures sent in the last week.</p>}
      {s && s.recent.length > 0 && (
        <ul className="divide-y rounded-lg border bg-card/40 px-4">
          {s.recent.map((f) => (
            <SentRow key={`${f.dossierRepo}-${f.runId}`} f={f} />
          ))}
        </ul>
      )}
    </div>
  );
}
