import { Link } from "react-router";
import { Cell, Dot, Quiet, SectionState, Stat } from "../brief/parts";
import type { Section } from "../api";
import type { AgentsWeek, LiftTrend, TrainingWeek } from "./api";
import { AgentsUsage } from "./AgentsUsage";
import { LiftSpark, TrainingGrid } from "./charts";
import { shortDay } from "./dates";

const usd = (n: number) => `$${n.toFixed(n < 10 ? 2 : 0)}`;

function RepoTable({ repos }: { repos: AgentsWeek["repos"] }) {
  if (repos.length === 0) return <Quiet>No agent runs this week.</Quiet>;
  return (
    <table className="w-full text-[12.5px]">
      <thead>
        <tr className="text-left text-[11px] text-muted-foreground">
          <th className="pb-1 font-normal">Repo</th>
          <th className="pb-1 text-right font-normal">Finished</th>
          <th className="pb-1 text-right font-normal">Failed</th>
          <th className="pb-1 text-right font-normal">Runs</th>
          <th className="pb-1 text-right font-normal">PRs</th>
          <th className="pb-1 text-right font-normal">Est. cost</th>
        </tr>
      </thead>
      <tbody className="tabular">
        {repos.map((r) => (
          <tr key={r.repo} className="border-t border-hairline">
            <td className="py-1 font-mono text-[12px]">{r.repo}</td>
            <td className="py-1 text-right">{r.finished}</td>
            <td className="py-1 text-right">{r.failed}</td>
            <td className="py-1 text-right">{r.runs}</td>
            <td className="py-1 text-right">{r.prsOpen}</td>
            <td className="py-1 text-right text-muted-foreground">{r.costUsd === null ? "–" : usd(r.costUsd)}</td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}

function Attention({ a }: { a: AgentsWeek }) {
  if (a.needsYouCount === 0 && a.reviewCount === 0) return <Quiet>Nothing is waiting on you right now.</Quiet>;
  return (
    <div className="space-y-1">
      <p className="micro-label">Still needs attention</p>
      {a.needsYou.map((t) => (
        <Link
          key={t.threadId}
          to={`/agents/${t.threadId}`}
          className="flex items-center gap-2 text-[12.5px] hover:text-foreground"
        >
          <Dot tone="needs" />
          <span className="truncate">{t.title}</span>
          <span className="ml-auto font-mono text-[11px] text-muted-foreground">{t.repo}</span>
        </Link>
      ))}
      {a.reviewCount > 0 && (
        <Link to="/review" className="block text-[12px] text-muted-foreground hover:text-foreground">
          {a.reviewCount} finished {a.reviewCount === 1 ? "run" : "runs"} to review
        </Link>
      )}
    </div>
  );
}

export function AgentsCard({ section, className }: { section: Section<AgentsWeek>; className?: string }) {
  const a = section.data;
  return (
    <Cell label="Agents" meta={a ? `${a.runs} runs` : undefined} to="/agents" className={className}>
      <SectionState section={section} />
      {a && (
        <div className="space-y-3">
          <div className="grid grid-cols-5 gap-3">
            <Stat value={a.finished} label="finished" tone="done" />
            <Stat value={a.failed} label="failed" tone={a.failed > 0 ? "failed" : "muted"} />
            <Stat value={a.prsOpen} label="PRs open" />
            <Stat value={a.merged ?? "–"} label="merged" tone={a.merged ? "done" : "muted"} />
            <Stat value={a.costUsd === null ? "–" : `≈ ${usd(a.costUsd)}`} label="API-equiv. cost" />
          </div>
          <RepoTable repos={a.repos} />
          <AgentsUsage a={a} />
          <Attention a={a} />
        </div>
      )}
    </Cell>
  );
}

function trendLabel(l: LiftTrend): string {
  const unit = l.repsOnly ? " reps" : " kg";
  if (l.bestThisWeek === null) return "not trained this week";
  const best = `${Math.round(l.bestThisWeek)}${unit}`;
  if (l.bestBefore === null) return best;
  const delta = Math.round(l.bestThisWeek - l.bestBefore);
  return `${best} · ${delta >= 0 ? "+" : ""}${delta} vs best`;
}

export function TrainingCard({ section, className }: { section: Section<TrainingWeek>; className?: string }) {
  const t = section.data;
  return (
    <Cell label="Training" meta={t ? `${t.done}/${t.planned} sessions` : undefined} to="/training/progress" className={className}>
      <SectionState section={section} />
      {t && (
        <div className="space-y-3">
          <TrainingGrid cells={t.cells} />
          <div className="grid grid-cols-3 gap-3">
            <Stat value={`${t.done}/${t.planned}`} label="sessions" tone="done" />
            <Stat value={t.prs.length} label="PRs" tone={t.prs.length > 0 ? "needs" : "muted"} />
            <Stat value={Math.round(t.volume).toLocaleString()} label="volume (kg)" />
          </div>
          {t.prs.map((p) => (
            <p key={`${p.name}-${p.date}`} className="flex items-center gap-2 text-[12.5px]">
              <Dot tone="needs" />
              <span className="truncate">{p.name}</span>
              <span className="ml-auto text-[11px] text-muted-foreground tabular">
                {p.repsOnly ? `${p.reps} reps` : `${p.weight} kg × ${p.reps}`} · {shortDay(p.date)}
              </span>
            </p>
          ))}
          {t.lifts.length > 0 && <p className="micro-label">Top lifts</p>}
          {t.lifts.map((l) => (
            <div key={l.key} className="flex items-center gap-3 text-[12.5px]">
              <span className="min-w-0 flex-1 truncate">{l.name}</span>
              <span className="text-[11px] text-muted-foreground tabular">{trendLabel(l)}</span>
              <LiftSpark points={l.points} />
            </div>
          ))}
        </div>
      )}
    </Cell>
  );
}
