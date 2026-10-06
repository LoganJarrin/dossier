import { useMemo, useState } from "react";
import { Link } from "react-router";
import { AlarmClock, ChevronRight } from "lucide-react";
import { PageHeader } from "@/components/dossier/PageHeader";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";
import { MODELS, type Thread } from "../api";
import { formatCost } from "../format";
import { useThreads } from "../hooks";
import { RepoAvatar, StateChip } from "../components/StatusDot";
import { PinButton } from "../components/PinButton";
import { HelpInbox } from "../help/HelpInbox";
import { RowLifecycleAction } from "../lifecycle/RowAction";
import { splitSections, wokeUp } from "../lifecycle/sections";
import { localTimeZone, wakeLabel } from "../lifecycle/snooze";
import { timeAgo } from "@/lib/format";

const COLS = "grid-cols-[110px_minmax(0,1fr)_200px_90px_70px_90px]";

function ThreadRow({ t, snoozed }: { t: Thread; snoozed?: boolean }) {
  const now = new Date();
  return (
    <Link
      to={`/agents/${t.id}`}
      className={cn("group/thread grid items-center border-b border-hairline px-6 py-2 text-[12.5px] hover:bg-accent/40", COLS, t.archived && "opacity-60")}
    >
      <span><StateChip state={t.state} /></span>
      <span className="flex min-w-0 items-center gap-1.5 pr-4">
        <PinButton thread={t} />
        <span className="truncate">{t.title}</span>
        {wokeUp(t, now) && <span title="Back from a snooze"><AlarmClock className="size-3 shrink-0 text-muted-foreground" aria-label="Back from a snooze" /></span>}
        <RowLifecycleAction thread={t} className="ml-auto" />
      </span>
      <span className="flex items-center gap-1.5 truncate font-mono text-[11.5px] text-muted-foreground">
        <RepoAvatar name={t.repoName} size={12} />
        {t.repoName} · {t.branch.replace(/^dossier\//, "")}
      </span>
      <span className="text-[11.5px] text-muted-foreground">{MODELS.find((m) => m.id === t.model)?.label ?? t.model}</span>
      <span className="font-mono text-[11.5px] text-muted-foreground tabular">{formatCost(t.totalCostUsd)}</span>
      <span className="text-[11.5px] text-muted-foreground" title={snoozed ? "Wakes" : undefined}>
        {snoozed && t.snoozedUntil ? wakeLabel(new Date(t.snoozedUntil), now, localTimeZone()) : timeAgo(t.updatedAt)}
      </span>
    </Link>
  );
}

/** A section header (Snoozed, Settled) that folds its rows. */
function Section({ label, items, snoozed, defaultOpen }: { label: string; items: Thread[]; snoozed?: boolean; defaultOpen: boolean }) {
  const [open, setOpen] = useState(defaultOpen);
  if (items.length === 0) return null;
  return (
    <>
      <button onClick={() => setOpen(!open)} className="flex w-full items-center gap-2 border-b bg-muted/30 px-6 py-1.5 text-left">
        <ChevronRight className={cn("size-3 text-muted-foreground transition-transform", open && "rotate-90")} />
        <span className="micro-label">{label}</span>
        <span className="text-[11px] text-muted-foreground tabular">{items.length}</span>
      </button>
      {open && items.map((t) => <ThreadRow key={t.id} t={t} snoozed={snoozed} />)}
    </>
  );
}

/** All threads as a listkit-style table with chip columns: active (pinned first), then Snoozed and Settled. */
export function AgentsPage() {
  const [archived, setArchived] = useState(false);
  const threads = useThreads(archived);
  const list = threads.data ?? [];
  const sections = useMemo(() => splitSections(threads.data ?? [], new Date()), [threads.data]);
  return (
    <div className="flex h-full flex-col">
      <PageHeader
        title="Agents"
        description={`${sections.active.length} active · ${sections.snoozed.length} snoozed · ${sections.settled.length} settled`}
        actions={
          <Button size="sm" variant="ghost" onClick={() => setArchived(!archived)}>
            {archived ? "Hide archived" : "Show archived"}
          </Button>
        }
      />
      <div className="min-h-0 flex-1 overflow-y-auto">
        <HelpInbox />
        <div className={cn("sticky top-0 z-10 grid border-b bg-background px-6 py-2", COLS)}>
          {["Status", "Task", "Repo · branch", "Model", "Cost", "Updated"].map((h) => (
            <span key={h} className="micro-label">{h}</span>
          ))}
        </div>
        {list.length === 0 && (
          <p className="px-6 py-10 text-center text-[13px] text-muted-foreground">
            No threads yet. Start one from the Home composer.
          </p>
        )}
        {sections.active.map((t) => <ThreadRow key={t.id} t={t} />)}
        <Section label="Snoozed" items={sections.snoozed} snoozed defaultOpen />
        <Section label="Settled" items={sections.settled} defaultOpen={false} />
      </div>
    </div>
  );
}
