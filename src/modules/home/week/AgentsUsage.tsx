import { cn } from "@/lib/utils";
import { change, formatDuration, formatTokens } from "@/modules/agents/usage/format";
import type { AgentsWeek } from "./api";

function Delta({ cur, prev }: { cur: number; prev: number | null }) {
  const c = change(cur, prev);
  if (!c.label) return null;
  return (
    <span className={cn("ml-1.5 font-mono text-[10.5px]", c.trend === "up" || c.trend === "new" ? "text-running" : "text-muted-foreground")}>
      {c.label}
    </span>
  );
}

/** Agent time and tokens per repo for the reviewed week, against the week before. */
export function AgentsUsage({ a }: { a: AgentsWeek }) {
  const t = a.usageTotals;
  const p = a.prevUsageTotals;
  if (a.usage.length === 0) return null;
  return (
    <div className="space-y-1">
      <p className="micro-label">
        Agent time · {formatDuration(t.runTimeMs)}
        <Delta cur={t.runTimeMs} prev={p.runTimeMs} /> · {formatTokens(t.tokens)} tokens
        <Delta cur={t.tokens} prev={p.tokens} />
      </p>
      <table className="w-full text-[12.5px]">
        <thead>
          <tr className="text-left text-[11px] text-muted-foreground">
            <th className="pb-1 font-normal">Repo</th>
            <th className="pb-1 text-right font-normal">Time</th>
            <th className="pb-1 text-right font-normal">Tokens</th>
            <th className="pb-1 text-right font-normal">Week before</th>
          </tr>
        </thead>
        <tbody className="tabular">
          {a.usage.map((r) => (
            <tr key={r.repoId} className="border-t border-hairline">
              <td className="py-1 font-mono text-[12px]">{r.repo}</td>
              <td className="py-1 text-right">
                {formatDuration(r.usage.runTimeMs)}
                <Delta cur={r.usage.runTimeMs} prev={r.prevRunTimeMs} />
              </td>
              <td className="py-1 text-right">
                {formatTokens(r.usage.tokens)}
                <Delta cur={r.usage.tokens} prev={r.prevTokens} />
              </td>
              <td className="py-1 text-right text-muted-foreground">
                {formatDuration(r.prevRunTimeMs ?? 0)} · {formatTokens(r.prevTokens ?? 0)}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}
