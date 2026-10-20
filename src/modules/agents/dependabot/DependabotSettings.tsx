import { ExternalLink, RefreshCw } from "lucide-react";
import { useNavigate } from "react-router";
import { Button } from "@/components/ui/button";
import { formatWhen } from "../watcher";
import { useDependabotCheckNow, useDependabotStatus, type RepoReport, type RunView } from "./api";
import { plural } from "@/lib/format";
import { openExternal } from "@/lib/open";

function LinkButton({ url, children, tone }: { url: string; children: string; tone?: string }) {
  return (
    <button
      type="button"
      onClick={() => openExternal(url)}
      className={`inline-flex items-center gap-1 hover:underline ${tone ?? "text-muted-foreground"}`}
      title={url}
    >
      {children}
      <ExternalLink className="size-3" />
    </button>
  );
}

function RepoRow({ r }: { r: RepoReport }) {
  const navigate = useNavigate();
  const failing = r.prs.filter((p) => p.checks === "failing").length;
  return (
    <li className="space-y-1 py-2 text-[12.5px]">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
        <span className="font-mono text-[12px]">{r.repo}</span>
        {r.prs.length > 0 && (
          <LinkButton url={r.prsUrl}>{`${plural(r.prs.length, "PR", "PRs")}${failing ? ` · ${failing} failing` : ""}`}</LinkButton>
        )}
        {r.alerts.length > 0 && (
          <LinkButton url={r.alertsUrl} tone="text-failed">
            {plural(r.alerts.length, "alert", "alerts")}
          </LinkButton>
        )}
        {r.threadId ? (
          <button type="button" className="ml-auto text-[11.5px] text-running hover:underline" onClick={() => navigate(`/agents/${r.threadId}`)}>
            Open thread in {r.dossierRepo}
          </button>
        ) : (
          <span className="ml-auto text-[11.5px] text-faint">{r.dossierRepo ? r.dossierRepo : "Not in Dossier, report only"}</span>
        )}
      </div>
      {r.delivery && <p className="text-[11.5px] text-muted-foreground">{r.delivery}</p>}
      {r.error && <p className="text-[11.5px] text-failed">{r.error}</p>}
    </li>
  );
}

function LastAttempt({ run }: { run: RunView }) {
  const why = run.status === "network" ? "the network dropped; it runs again once Dossier is back online" : run.error;
  return (
    <p className="text-[12px] text-failed">
      The check at {formatWhen(run.finishedAt)} did not finish: {why}
    </p>
  );
}

/** Settings → Dependabot. */
export function DependabotSettings() {
  const status = useDependabotStatus();
  const check = useDependabotCheckNow();
  const s = status.data;
  const busy = check.isPending || !!s?.running;
  const run = s?.lastOk ?? null;
  const reports = run?.summary.repos ?? [];
  const withFindings = reports.filter((r) => r.prs.length > 0 || r.alerts.length > 0);
  const errorsOnly = reports.filter((r) => r.prs.length === 0 && r.alerts.length === 0);

  return (
    <div className="space-y-3">
      <p className="text-[12px] leading-relaxed text-muted-foreground">
        Once a week Dossier asks GitHub, through the signed-in gh CLI, for the open Dependabot pull requests and security alerts
        in every active repository you and your organisations own. For a repository registered in Dossier, the findings go to
        one long-lived Dependabot thread, where an agent reproduces each update on its own branch and fixes what breaks; it
        never pushes, merges or closes pull requests, so the work waits for you in Review. Other repositories are only listed
        here.
      </p>
      <div className="flex flex-wrap items-center gap-3 text-[12.5px]">
        <span>
          {run ? `Last run ${formatWhen(run.finishedAt)} · ${plural(run.summary.reposChecked, "repository", "repositories")}` : "Not run yet"}
        </span>
        <span className="text-faint">
          {s?.nextDueAt ? `Next due ${formatWhen(s.nextDueAt)}` : "Runs on the next online check"}
        </span>
        <Button size="sm" variant="outline" className="ml-auto" disabled={busy} onClick={() => check.mutate()}>
          <RefreshCw className={busy ? "animate-spin" : undefined} /> {busy ? "Checking…" : "Check now"}
        </Button>
      </div>
      {s?.lastAttempt && s.lastAttempt.status !== "ok" && <LastAttempt run={s.lastAttempt} />}
      {status.isLoading && <p className="text-[12.5px] text-muted-foreground">Loading…</p>}
      {run && withFindings.length === 0 && (
        <p className="text-[12.5px] text-muted-foreground">No open Dependabot pull requests or alerts.</p>
      )}
      {reports.length > 0 && (
        <ul className="divide-y rounded-lg border bg-card/40 px-4">
          {[...withFindings, ...errorsOnly].map((r) => (
            <RepoRow key={r.repo} r={r} />
          ))}
        </ul>
      )}
      {run && run.summary.alertsOff.length > 0 && (
        <p className="text-[11.5px] text-faint">
          Alerts are turned off or not readable for {run.summary.alertsOff.join(", ")}.
        </p>
      )}
    </div>
  );
}
