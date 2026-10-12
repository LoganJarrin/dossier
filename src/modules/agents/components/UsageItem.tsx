import { cn } from "@/lib/utils";
import type { UsageView } from "../api";
import { resetTime } from "../format";
import { useUsage } from "../hooks";

const LIMIT_NAMES: Record<string, string> = {
  five_hour: "5-hour limit",
  seven_day: "weekly limit",
  seven_day_opus: "weekly Opus limit",
  seven_day_sonnet: "weekly Sonnet limit",
  seven_day_overage_included: "weekly limit",
  overage: "usage credits",
};

function label(u: UsageView): string {
  const head = u.percent !== null ? `Usage ${Math.round(u.percent)}%` : u.level === "limited" ? "Usage limit reached" : "Usage";
  const when = resetTime(u.resetsAt);
  return when ? `${head} · resets ${when}` : head;
}

function title(u: UsageView): string {
  const limit = u.limitType ? LIMIT_NAMES[u.limitType] ?? u.limitType : "usage limit";
  const parts = [`Reported by Claude Code for your ${limit}, shared with your other Claude sessions.`];
  if (u.held) parts.push(`Queued agents wait at ${Math.round(u.thresholdPct)}% or above until it resets.`);
  if (u.level === "limited") parts.push(u.autoResume ? "Paused agents resume shortly after the reset." : "Auto-resume is off.");
  return parts.join(" ");
}

/** "Usage 72% · resets 4:10pm" in the status bar; amber when warning, red when limited. */
export function UsageItem() {
  const q = useUsage();
  const u = q.data;
  if (!u || !u.known) return null;
  return (
    <span
      title={title(u)}
      className={cn("tabular", u.level === "warning" && "text-needs", u.level === "limited" && "text-failed")}
    >
      {label(u)}
    </span>
  );
}
