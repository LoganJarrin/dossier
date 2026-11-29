import { useState } from "react";
import { ExternalLink, Pencil, Play, Plus, Trash2 } from "lucide-react";
import { useNavigate } from "react-router";
import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import type { Repo } from "../api";
import { useRepos } from "../hooks";
import { blankInput, toInput, useDeleteSchedule, useRunScheduleNow, useSchedules, useSetScheduleEnabled, type Schedule } from "./api";
import { outcomeLabel, outcomeTone, specLabel, whenLabel } from "./labels";
import { ScheduleForm } from "./ScheduleForm";

const TONE_CLASS = { ok: "text-muted-foreground", muted: "text-faint", bad: "text-failed" } as const;

function LastRun({ s }: { s: Schedule }) {
  const navigate = useNavigate();
  if (!s.lastOutcome) return <p className="text-[11.5px] text-faint">Not run yet</p>;
  // Skips and waits don't stamp the run time; their note says which run it was.
  const ran = s.lastOutcome === "started" || s.lastOutcome === "sent" || s.lastOutcome === "failed";
  const when = ran && s.lastRunAt ? ` · ${whenLabel(s.lastRunAt)}` : "";
  return (
    <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-[11.5px]">
      <span className={TONE_CLASS[outcomeTone(s.lastOutcome)]}>
        {outcomeLabel(s.lastOutcome)}
        {when}
      </span>
      {s.lastNote && s.lastOutcome !== "started" && s.lastOutcome !== "sent" && <span className="text-muted-foreground">{s.lastNote}</span>}
      {s.lastThreadId && (
        <button type="button" className="inline-flex items-center gap-1 text-running hover:underline" onClick={() => navigate(`/agents/${s.lastThreadId}`)}>
          <ExternalLink className="size-3" /> Open “{s.lastThreadTitle ?? s.name}”
        </button>
      )}
    </div>
  );
}

function ScheduleRow({ s, onEdit }: { s: Schedule; onEdit: () => void }) {
  const toggle = useSetScheduleEnabled();
  const remove = useDeleteSchedule();
  const runNow = useRunScheduleNow();
  const next = s.enabled && s.nextRunAt ? `Next run ${whenLabel(s.nextRunAt)}` : "Off";
  return (
    <li className="space-y-2 rounded-lg border bg-card/40 p-4">
      <div className="flex flex-wrap items-center gap-3">
        <Switch
          checked={s.enabled}
          disabled={toggle.isPending}
          onCheckedChange={(enabled) => toggle.mutate({ id: s.id, enabled })}
          aria-label={`Turn ${s.name} ${s.enabled ? "off" : "on"}`}
        />
        <span className="text-[13px] font-medium">{s.name}</span>
        <span className="font-mono text-[11.5px] text-muted-foreground">{s.repoName}</span>
        <span className="text-[12px] text-muted-foreground">
          {specLabel(s.spec)} · {s.target === "continue" ? "one continuing thread" : "new thread each time"}
        </span>
        <span className="ml-auto text-[11.5px] text-faint">{next}</span>
      </div>
      <p className="line-clamp-2 text-[12px] text-muted-foreground">{s.prompt}</p>
      <LastRun s={s} />
      <div className="flex flex-wrap items-center gap-2">
        <Button size="sm" variant="outline" disabled={runNow.isPending} onClick={() => runNow.mutate(s.id)}>
          <Play /> {runNow.isPending ? "Starting…" : "Run now"}
        </Button>
        <Button size="sm" variant="ghost" onClick={onEdit}>
          <Pencil /> Edit
        </Button>
        <Button
          size="sm"
          variant="ghost"
          className="ml-auto text-muted-foreground"
          disabled={remove.isPending}
          onClick={() => window.confirm(`Delete “${s.name}”? Its threads stay in Agents.`) && remove.mutate(s.id)}
        >
          <Trash2 /> Delete
        </Button>
      </div>
    </li>
  );
}

/** "new" for the add form, a schedule id while editing it, or none. */
type Editing = "new" | number | null;

function firstEnabledRepo(repos: Repo[]): number | null {
  return repos.find((r) => r.enabled)?.id ?? repos[0]?.id ?? null;
}

/** Settings → Scheduled prompts. */
export function ScheduledPromptsSettings() {
  const schedules = useSchedules();
  const repos = useRepos().data ?? [];
  const [editing, setEditing] = useState<Editing>(null);
  const done = () => setEditing(null);
  const list = schedules.data ?? [];

  return (
    <div className="space-y-3">
      <p className="text-[12px] leading-relaxed text-muted-foreground">
        A scheduled prompt sends the same instructions to an agent on a schedule you choose, either as a new thread each time or
        as a follow-up in one thread that carries on from the last run. Runs wait in the queue like any other, so the usage
        guard and the limit on agents working at once still apply, and nothing is pushed or merged without you.
      </p>
      {schedules.isLoading && <p className="text-[12.5px] text-muted-foreground">Loading…</p>}
      {!schedules.isLoading && list.length === 0 && editing !== "new" && (
        <p className="text-[12.5px] text-muted-foreground">No scheduled prompts yet.</p>
      )}
      {list.length > 0 && (
        <ul className="space-y-3">
          {list.map((s) =>
            editing === s.id ? (
              <li key={s.id} className="rounded-lg border bg-card/40 p-4">
                <ScheduleForm initial={toInput(s)} repos={repos} onDone={done} />
              </li>
            ) : (
              <ScheduleRow key={s.id} s={s} onEdit={() => setEditing(s.id)} />
            ),
          )}
        </ul>
      )}
      {editing === "new" ? (
        <div className="rounded-lg border bg-card/40 p-4">
          <ScheduleForm initial={blankInput(firstEnabledRepo(repos))} repos={repos} onDone={done} />
        </div>
      ) : (
        <Button size="sm" variant="outline" disabled={repos.length === 0} onClick={() => setEditing("new")}>
          <Plus /> Add scheduled prompt
        </Button>
      )}
    </div>
  );
}
