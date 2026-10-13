import { Link } from "react-router";
import { useThreads } from "@/modules/agents/hooks";
import { useSettingState } from "@/lib/settings";
import { cn } from "@/lib/utils";
import type { Brief } from "../api";
import type { AssignmentsWeek } from "./assignments";
import { stripes } from "./parts";
import { areaStats, daySentence, ratio, type AreaStat } from "./stats";

/**
 * `core.ownerName`, trimmed. Until Settings stores one, the backend answers
 * with the name in personal.toml. Empty while loading or when unusable, and
 * the greeting then goes without a name.
 */
function useOwnerName(): string {
  const { value, ready } = useSettingState<unknown>("core.ownerName", "");
  const name = ready && typeof value === "string" ? value.trim() : "";
  return name.length <= 40 ? name : "";
}

function localGreeting(d = new Date()): string {
  const h = d.getHours();
  if (h < 5) return "Working late";
  if (h < 12) return "Good morning";
  if (h < 18) return "Good afternoon";
  return "Good evening";
}

/** Hatched bar: one segment per area, the done share in full stripes. */
function ProgressBar({ stats }: { stats: AreaStat[] }) {
  const shown = stats.filter((s) => s.available);
  if (shown.length === 0) return null;
  return (
    <div className="flex h-2.5 gap-1.5" role="img" aria-label="Today's progress by area">
      {shown.map((s) => (
        <div
          key={s.id}
          title={`${s.label}: ${s.done}/${s.total}`}
          className="relative min-w-6 flex-1 overflow-hidden rounded-full"
          style={{ backgroundImage: stripes(s.color, true) }}
        >
          <div
            className="absolute inset-y-0 left-0 rounded-full transition-[width] duration-500"
            style={{ width: `${ratio(s) * 100}%`, backgroundImage: stripes(s.color) }}
          />
        </div>
      ))}
    </div>
  );
}

function StatCard({ s }: { s: AreaStat }) {
  const pct = Math.round(ratio(s) * 100);
  const chip = !s.available ? "Off" : (s.chip ?? `${pct}%`);
  return (
    <Link
      to={s.to}
      className="group min-w-0 rounded-lg border bg-card/60 px-3.5 py-3 transition-colors hover:bg-card"
    >
      <div className="flex items-center gap-2 text-[13px] text-foreground/90">
        <span className="size-2 shrink-0 rounded-full" style={{ background: s.color }} />
        <span className="truncate">{s.label}</span>
      </div>
      <div className="mt-1.5 flex items-end justify-between gap-2">
        <p className="text-[22px] leading-none font-light tabular">
          {s.available && s.total > 0 ? (
            <>
              {s.done}
              <span className="text-muted-foreground/70">/{s.total}</span>
            </>
          ) : (
            <span className="text-muted-foreground/70">—</span>
          )}
        </p>
        <span className="shrink-0 rounded-full bg-muted px-2 py-0.5 text-[11px] text-muted-foreground tabular">
          {chip}
        </span>
      </div>
    </Link>
  );
}

/**
 * Home's snapshot under the composer: a greeting with one sentence about the
 * day, a hatched progress bar split by area, and a card per area.
 */
export function Snapshot({ brief, assignments, day }: { brief: Brief | undefined; assignments: AssignmentsWeek; day: string }) {
  const name = useOwnerName();
  const threads = useThreads();
  const stats = areaStats(brief, assignments, threads.data, day);
  const greeting = brief?.greeting || localGreeting();
  return (
    <section aria-label="Today's snapshot">
      <h2 className="text-[22px] font-medium tracking-tight">
        {name ? `${greeting}, ${name}` : greeting}
      </h2>
      <p className={cn("mt-1 text-[14px] text-muted-foreground", !brief && "animate-pulse")}>
        {brief ? daySentence(brief, assignments) : "Putting your day together…"}
      </p>
      <div className="mt-6">
        <ProgressBar stats={stats} />
      </div>
      <div className="mt-3 grid grid-cols-1 gap-2.5 min-[480px]:grid-cols-2 lg:grid-cols-4">
        {stats.map((s) => (
          <StatCard key={s.id} s={s} />
        ))}
      </div>
    </section>
  );
}
