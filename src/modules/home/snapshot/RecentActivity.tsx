import { useNavigate } from "react-router";
import { History } from "lucide-react";
import { StateChip } from "@/modules/agents/components/StatusDot";
import { useThreads } from "@/modules/agents/hooks";
import { useMailRules } from "@/modules/agents/mailAuto/api";
import { useTutorSessions } from "@/modules/study/api";
import { today } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import type { Assignment } from "./assignments";
import { buildActivity, when, type ActivityRow } from "./activity";
import { GhostAction, SectionTitle, ToneChip } from "./parts";

function yesterday(now: Date): string {
  const d = new Date(now);
  d.setDate(d.getDate() - 1);
  return today(d);
}

function Status({ row }: { row: ActivityRow }) {
  return row.status.kind === "agent" ? (
    <StateChip state={row.status.state} />
  ) : (
    <ToneChip tone={row.status.tone}>{row.status.label}</ToneChip>
  );
}

const HEAD = "px-3 py-2 text-left text-[12px] font-normal text-muted-foreground";
const CELL = "px-3 py-2.5 align-middle";

/**
 * Agent threads, tutor sessions (today and yesterday), this week's
 * assignments and mail automations, merged by how close they are to now.
 */
export function RecentActivity({ assignments, now }: { assignments: Assignment[]; now: Date }) {
  const navigate = useNavigate();
  const threads = useThreads();
  const rules = useMailRules();
  const tutorToday = useTutorSessions(today(now));
  const tutorYesterday = useTutorSessions(yesterday(now));
  const rows = buildActivity(
    {
      threads: threads.data,
      tutor: [...(tutorToday.data ?? []), ...(tutorYesterday.data ?? [])],
      assignments,
      rules: rules.data,
    },
    now,
  );
  const loading = threads.isLoading && rows.length === 0;

  return (
    <section aria-label="Recent activity">
      <SectionTitle
        icon={History}
        title="Recent activity"
        actions={<GhostAction onClick={() => navigate("/agents")}>View all</GhostAction>}
      />
      <div className="overflow-hidden rounded-lg border bg-card/60">
        <table className="w-full table-fixed text-[13px]">
          <thead className="border-b">
            <tr>
              <th className={HEAD}>Description</th>
              <th className={cn(HEAD, "hidden w-[112px] sm:table-cell")}>Area</th>
              <th className={cn(HEAD, "w-[124px]")}>Status</th>
              <th className={cn(HEAD, "w-[84px] text-right")}>When</th>
            </tr>
          </thead>
          <tbody>
            {rows.map((r) => (
              <tr
                key={r.key}
                onClick={r.to ? () => navigate(r.to as string) : undefined}
                onKeyDown={(e) => r.to && e.key === "Enter" && navigate(r.to)}
                tabIndex={r.to ? 0 : undefined}
                className={cn("border-b last:border-b-0", r.to && "cursor-pointer outline-none hover:bg-muted/40 focus-visible:bg-muted/40")}
              >
                <td className={CELL}>
                  <p className="truncate">{r.description}</p>
                  {r.detail && <p className="truncate text-[12px] text-muted-foreground">{r.detail}</p>}
                </td>
                <td className={cn(CELL, "hidden text-muted-foreground sm:table-cell")}>{r.area}</td>
                <td className={cn(CELL, "overflow-hidden")}>
                  <Status row={r} />
                </td>
                <td className={cn(CELL, "text-right text-muted-foreground tabular")}>{when(r.at, now)}</td>
              </tr>
            ))}
            {rows.length === 0 && (
              <tr>
                <td colSpan={4} className="px-3 py-6 text-center text-[12.5px] text-muted-foreground">
                  {loading ? "Loading…" : "Nothing has happened yet today."}
                </td>
              </tr>
            )}
          </tbody>
        </table>
      </div>
    </section>
  );
}
