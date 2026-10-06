import { Link } from "react-router";
import { cn } from "@/lib/utils";
import { useQueueStatus } from "../hooks";
import { UsageItem } from "./UsageItem";

/** "1 needs you · 3 working · Queued (3)" in the bottom bar, followed by the
 * Claude usage item. */
export function StatusItem() {
  const q = useQueueStatus();
  const d = q.data;
  if (!d) return <span className="text-faint">agents</span>;
  const needs = d.needsYou + (d.helpPending ?? 0);
  const idle = needs === 0 && d.working === 0 && d.queued === 0 && d.paused === 0;
  return (
    <span className="flex items-center gap-3">
      <Link to="/agents" className="flex items-center gap-1.5 hover:text-foreground">
        <span className={cn("inline-block size-1.5 rounded-full", needs > 0 ? "bg-needs" : d.working > 0 ? "bg-running" : "bg-faint")} />
        {idle ? (
          <span>No agents running</span>
        ) : (
          <span className="tabular">
            {needs > 0 && <span className="text-needs">{needs} needs you · </span>}
            {d.working} working · Queued ({d.queued})
            {d.paused > 0 && <span className="text-needs"> · {d.paused} paused</span>}
            {d.heldForUsage && <span className="text-needs"> · held: usage</span>}
            {d.heldForMemory && <span className="text-needs"> · held: low memory</span>}
          </span>
        )}
      </Link>
      <UsageItem />
    </span>
  );
}
