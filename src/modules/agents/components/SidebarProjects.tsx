import { useMemo, useState } from "react";
import { NavLink } from "react-router";
import { AlarmClock, ChevronRight, History } from "lucide-react";
import { cn } from "@/lib/utils";
import type { Thread } from "../api";
import { useRepos, useThreads } from "../hooks";
import { splitSections, wokeUp } from "../lifecycle/sections";
import { localTimeZone, wakeLabel } from "../lifecycle/snooze";
import { RepoAvatar, StatusIcon } from "./StatusDot";
import { PinButton } from "./PinButton";

const PER_REPO = 8;
const PER_GROUP = 12;

const rowClass = ({ isActive }: { isActive: boolean }) =>
  cn(
    "group/thread ml-4 flex h-7 items-center gap-2 rounded-md px-2 text-[12px] text-sidebar-foreground/75 hover:bg-sidebar-accent hover:text-sidebar-accent-foreground",
    isActive && "bg-sidebar-accent text-sidebar-accent-foreground",
  );

/** A collapsed-by-default group below the projects: Snoozed (soonest first) or Settled. */
function LifecycleGroup({ label, items, snoozed }: { label: string; items: Thread[]; snoozed?: boolean }) {
  const [open, setOpen] = useState(false);
  if (items.length === 0) return null;
  const now = new Date();
  const zone = localTimeZone();
  return (
    <div className="mb-1">
      <button
        onClick={() => setOpen(!open)}
        className="flex h-7 w-full items-center gap-2 rounded-md px-2 text-[12.5px] text-sidebar-foreground/60 hover:bg-sidebar-accent"
      >
        <ChevronRight className={cn("size-3 text-faint transition-transform", open && "rotate-90")} />
        <span>{label}</span>
        <span className="ml-auto text-[10.5px] text-faint tabular">{items.length}</span>
      </button>
      {open &&
        items.slice(0, PER_GROUP).map((t) => (
          <NavLink key={t.id} to={`/agents/${t.id}`} className={rowClass} title={snoozed && t.snoozedUntil ? `Wakes ${wakeLabel(new Date(t.snoozedUntil), now, zone)}` : t.branch}>
            <StatusIcon state={t.state} />
            <span className="truncate text-sidebar-foreground/60">{t.title}</span>
            {snoozed && t.snoozedUntil && <span className="ml-auto shrink-0 text-[10.5px] text-faint">{wakeLabel(new Date(t.snoozedUntil), now, zone)}</span>}
          </NavLink>
        ))}
      {open && items.length > PER_GROUP && (
        <NavLink to="/agents" className="ml-4 flex h-6 items-center px-2 text-[11px] text-faint hover:text-sidebar-foreground">
          {items.length - PER_GROUP} more on the Agents page
        </NavLink>
      )}
    </div>
  );
}

/** "Projects" tree: repo → worktree threads with Berth status icons, pinned first (the list arrives in that order). */
export function SidebarProjects() {
  const repos = useRepos();
  const threads = useThreads();
  const [closed, setClosed] = useState<Record<number, boolean>>({});

  // Settled and snoozed threads leave the project lists before the per-repo cut.
  const sections = useMemo(() => splitSections(threads.data ?? [], new Date()), [threads.data]);
  const byRepo = useMemo(() => {
    const m = new Map<number, Thread[]>();
    for (const t of sections.active) {
      const list = m.get(t.repoId) ?? [];
      list.push(t);
      m.set(t.repoId, list);
    }
    return m;
  }, [sections.active]);

  const list = (repos.data ?? []).filter((r) => r.enabled);
  if (list.length === 0) return null;

  return (
    <div className="pb-3">
      <p className="micro-label px-2.5 pb-1.5">Projects</p>
      {list.map((r) => {
        const items = (byRepo.get(r.id) ?? []).slice(0, PER_REPO);
        const open = !closed[r.id];
        return (
          <div key={r.id} className="mb-1">
            <button
              onClick={() => setClosed((c) => ({ ...c, [r.id]: open }))}
              className="flex h-7 w-full items-center gap-2 rounded-md px-2 text-[12.5px] text-sidebar-foreground/90 hover:bg-sidebar-accent"
            >
              <ChevronRight className={cn("size-3 text-faint transition-transform", open && "rotate-90")} />
              <RepoAvatar name={r.name} size={14} />
              <span className="truncate">{r.name}</span>
              {items.length > 0 && <span className="ml-auto text-[10.5px] text-faint tabular">{items.length}</span>}
            </button>
            {open && (
              <NavLink
                to={`/repos/${r.id}/history`}
                className={({ isActive }) =>
                  cn(
                    "ml-4 flex h-7 items-center gap-2 rounded-md px-2 text-[12px] text-sidebar-foreground/60 hover:bg-sidebar-accent hover:text-sidebar-accent-foreground",
                    isActive && "bg-sidebar-accent text-sidebar-accent-foreground",
                  )
                }
              >
                <History className="size-3.5 shrink-0" />
                <span className="truncate">History</span>
              </NavLink>
            )}
            {open &&
              items.map((t) => (
                <NavLink key={t.id} to={`/agents/${t.id}`} className={rowClass} title={t.branch}>
                  <StatusIcon state={t.state} />
                  <span className="truncate">{t.title}</span>
                  {wokeUp(t, new Date()) && (
                    <span title="Back from a snooze"><AlarmClock className="size-3 shrink-0 text-faint" aria-label="Back from a snooze" /></span>
                  )}
                  <PinButton thread={t} className="ml-auto" />
                </NavLink>
              ))}
          </div>
        );
      })}
      <LifecycleGroup label="Snoozed" items={sections.snoozed} snoozed />
      <LifecycleGroup label="Settled" items={sections.settled} />
    </div>
  );
}
