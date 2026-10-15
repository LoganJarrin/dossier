import { useState } from "react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { errorMessage } from "@/lib/ipc";
import { storageApi, type Recommendation, type Tier } from "./api";
import { CleanDialog } from "./CleanDialog";
import { defaultSelection, runnableSelected } from "./cleanText";

import { RecRow } from "./RecRow";
import { formatBytes } from "@/lib/format";

const GROUPS: { tier: Tier; label: string; chip: string }[] = [
  { tier: "safe", label: "Safe to remove", chip: "bg-done/12 text-done" },
  { tier: "review", label: "Review first", chip: "bg-needs/12 text-needs" },
];

async function copyScript(ids: string[]) {
  try {
    const script = await storageApi.script(ids);
    await navigator.clipboard.writeText(script);
    toast.success("Cleanup script copied. Paste it into Terminal, read it, then run it.");
  } catch (e) {
    toast.error(errorMessage(e));
  }
}

/** The right-hand panel: grouped rows, selection, the cleanup run and the script. */
export function Recommendations({
  recs,
  home,
  selected,
  busy,
  onSelect,
}: {
  recs: Recommendation[];
  home: string;
  selected: ReadonlySet<string>;
  /** A scan or another cleanup is running. */
  busy: boolean;
  onSelect: (next: Set<string>) => void;
}) {
  const [running, setRunning] = useState<Recommendation[] | null>(null);
  const chosen = recs.filter((r) => selected.has(r.id));
  const chosenBytes = chosen.reduce((a, r) => a + r.bytes, 0);
  const runnable = runnableSelected(recs, selected);
  const runnableBytes = runnable.reduce((a, r) => a + r.bytes, 0);
  const toggle = (id: string, on: boolean) => {
    const next = new Set(selected);
    if (on) next.add(id);
    else next.delete(id);
    onSelect(next);
  };
  return (
    <section className="flex h-full min-h-0 flex-col rounded-lg border bg-card/60">
      <header className="px-4 pt-3.5 pb-3">
        <h2 className="text-[14px] font-medium">Recommendations</h2>
        <p className="text-[12.5px] text-muted-foreground">Select items to clean up now, or copy them as a script.</p>
      </header>
      <div className="min-h-0 flex-1 overflow-y-auto border-t">
        {recs.length === 0 && (
          <p className="px-4 py-6 text-[12.5px] text-muted-foreground">
            Nothing stands out as safe to remove. Rescan after a busy week of builds and installs.
          </p>
        )}
        {GROUPS.map((g) => {
          const items = recs.filter((r) => r.tier === g.tier);
          if (items.length === 0) return null;
          const total = items.reduce((a, r) => a + r.bytes, 0);
          return (
            <div key={g.tier}>
              <div className="flex items-center justify-between border-b border-hairline bg-muted/20 px-3 py-1.5">
                <span className={`rounded-full px-2 py-0.5 text-[11px] font-medium ${g.chip}`}>{g.label}</span>
                <span className="font-mono text-[11.5px] text-muted-foreground tabular">{formatBytes(total)}</span>
              </div>
              <ul>
                {items.map((r) => (
                  <RecRow
                    key={r.id}
                    r={r}
                    home={home}
                    checked={selected.has(r.id)}
                    busy={busy}
                    onCheck={(on) => toggle(r.id, on)}
                    onClean={() => setRunning([r])}
                  />
                ))}
              </ul>
            </div>
          );
        })}
      </div>
      <footer className="flex flex-wrap items-center gap-2 border-t px-4 py-3">
        <p className="mr-auto text-[12.5px] text-muted-foreground">
          <span className="font-mono text-foreground tabular">{formatBytes(chosenBytes)}</span> selected · {chosen.length}{" "}
          {chosen.length === 1 ? "item" : "items"}
        </p>
        <Button size="sm" variant="ghost" onClick={() => onSelect(defaultSelection(recs))}>
          Select safe
        </Button>
        <Button size="sm" variant="outline" disabled={chosen.length === 0} onClick={() => copyScript(chosen.map((r) => r.id))}>
          Copy script
        </Button>
        <Button
          size="sm"
          disabled={runnable.length === 0 || busy}
          title={busy ? "Wait for the scan or cleanup to finish." : undefined}
          onClick={() => setRunning(runnable)}
        >
          Clean up selected ({formatBytes(runnableBytes)})
        </Button>
      </footer>
      <CleanDialog items={running} home={home} onClose={() => setRunning(null)} />
    </section>
  );
}
