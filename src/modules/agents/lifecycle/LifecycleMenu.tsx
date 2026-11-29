import { useMemo, useState } from "react";
import { AlarmClock, Archive, ArchiveRestore, Sun } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { DropdownMenuItem, DropdownMenuSub, DropdownMenuSubContent, DropdownMenuSubTrigger } from "@/components/ui/dropdown-menu";
import { Input } from "@/components/ui/input";
import type { Thread } from "../api";
import { isActive } from "../format";
import { useSettleThread, useSnoozeThread, useWakeThread } from "./hooks";
import { sectionOf } from "./sections";
import { localTimeZone, parseCustom, snoozePresets, toLocalInput, wakeLabel } from "./snooze";

/**
 * Settle / Snooze / Wake items for a thread's "…" menu. "Custom…" asks the
 * parent to open `CustomSnoozeDialog` (a dialog can't live inside the menu,
 * which closes on select).
 */
export function LifecycleMenuItems({ thread, onCustom }: { thread: Thread; onCustom: () => void }) {
  const settle = useSettleThread();
  const snooze = useSnoozeThread();
  const wake = useWakeThread();
  const section = sectionOf(thread, new Date());
  const zone = localTimeZone();
  const presets = useMemo(() => snoozePresets(new Date(), zone), [zone]);
  if (thread.archived || thread.sideOfThreadId) return null;
  const busy = isActive(thread.state);
  return (
    <>
      {section === "settled" ? (
        <DropdownMenuItem disabled={settle.isPending} onSelect={() => settle.mutate({ thread, settled: false })}>
          <ArchiveRestore />
          Un-settle
        </DropdownMenuItem>
      ) : (
        <DropdownMenuItem disabled={settle.isPending || busy} onSelect={() => settle.mutate({ thread, settled: true })} title={busy ? "Stop or wait for the run first" : "Done for now; a new message reopens it"}>
          <Archive />
          Settle
        </DropdownMenuItem>
      )}
      {section === "snoozed" ? (
        <DropdownMenuItem disabled={wake.isPending} onSelect={() => wake.mutate(thread.id)}>
          <Sun />
          Wake now
        </DropdownMenuItem>
      ) : (
        <DropdownMenuSub>
          <DropdownMenuSubTrigger>
            <AlarmClock />
            Snooze
          </DropdownMenuSubTrigger>
          <DropdownMenuSubContent className="w-60">
            {presets.map((p) => (
              <DropdownMenuItem key={p.id} disabled={snooze.isPending} onSelect={() => snooze.mutate({ thread, until: p.until })}>
                {p.label}
                <span className="ml-auto text-[11.5px] text-muted-foreground">{p.detail}</span>
              </DropdownMenuItem>
            ))}
            <DropdownMenuItem onSelect={onCustom}>Custom…</DropdownMenuItem>
          </DropdownMenuSubContent>
        </DropdownMenuSub>
      )}
    </>
  );
}

/** "Snooze until…": a date and time on the owner's clock, in the future. */
export function CustomSnoozeDialog({ thread, open, onOpenChange }: { thread: Thread; open: boolean; onOpenChange: (open: boolean) => void }) {
  const snooze = useSnoozeThread();
  const zone = localTimeZone();
  const [value, setValue] = useState(() => toLocalInput(new Date(Date.now() + 3 * 3_600_000), zone));
  const until = parseCustom(value, new Date(), zone);
  const submit = () => {
    if (!until) return;
    snooze.mutate({ thread, until }, { onSuccess: () => onOpenChange(false) });
  };
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="sm:max-w-sm">
        <DialogHeader>
          <DialogTitle>Snooze until…</DialogTitle>
          <DialogDescription>The thread leaves the list until then and its notifications are muted.</DialogDescription>
        </DialogHeader>
        <form onSubmit={(e) => { e.preventDefault(); submit(); }} className="space-y-2">
          <Input type="datetime-local" value={value} onChange={(e) => setValue(e.target.value)} aria-label="Wake time" />
          <p className="text-[12px] text-muted-foreground">{until ? `Wakes ${wakeLabel(until, new Date(), zone)}` : "Pick a time in the future."}</p>
          <DialogFooter>
            <Button type="button" size="sm" variant="ghost" onClick={() => onOpenChange(false)}>Cancel</Button>
            <Button type="submit" size="sm" disabled={!until || snooze.isPending}>Snooze</Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

/** Header chip: Settled, Snoozed until …, or Woke up. */
export function LifecycleChip({ thread }: { thread: Thread }) {
  const now = new Date();
  const section = sectionOf(thread, now);
  const chip = "inline-flex shrink-0 items-center gap-1 rounded-full border px-2 py-0.5 text-[11px] text-muted-foreground";
  if (section === "snoozed" && thread.snoozedUntil) {
    return <span className={chip} title="Notifications are muted until then"><AlarmClock className="size-3" />Snoozed until {wakeLabel(new Date(thread.snoozedUntil), now, localTimeZone())}</span>;
  }
  if (section === "settled") {
    const why = thread.settleReason === "idle" ? "settled after 7 quiet days" : thread.settleReason === "merged" ? "settled when its PR merged" : "settled";
    return <span className={chip} title={`Done for now (${why}); a new message reopens it`}><Archive className="size-3" />Settled</span>;
  }
  return null;
}
