import { cn } from "@/lib/utils";
import type { SlashEntry } from "./slash";

const KIND_LABEL: Record<SlashEntry["kind"], string> = { builtin: "Dossier", command: "Command", skill: "Skill" };

/** The `/` menu above the composer: arrows move, ↵ or Tab picks, Esc closes. */
export function SlashMenu({ entries, active, onPick, onHover, loading }: { entries: readonly SlashEntry[]; active: number; onPick: (e: SlashEntry) => void; onHover: (i: number) => void; loading: boolean }) {
  return (
    <div role="listbox" aria-label="Commands" className="absolute right-0 bottom-full left-0 z-20 mb-1 max-h-[260px] overflow-y-auto rounded-md border bg-popover p-1 text-[12px] shadow-md">
      {entries.length === 0 && <p className="px-2 py-1.5 text-muted-foreground">{loading ? "Reading the repo's commands…" : "No matching command"}</p>}
      {entries.map((e, i) => (
        <button
          key={`${e.kind}-${e.name}`}
          type="button"
          role="option"
          aria-selected={i === active}
          // Keep focus in the textarea.
          onMouseDown={(ev) => ev.preventDefault()}
          onClick={() => onPick(e)}
          onMouseEnter={() => onHover(i)}
          className={cn("flex w-full items-baseline gap-2 rounded px-2 py-1 text-left", i === active && "bg-accent")}
        >
          <span className="shrink-0 font-mono">/{e.name}</span>
          <span className="min-w-0 flex-1 truncate text-muted-foreground">{e.description}</span>
          <span className="shrink-0 text-[10px] text-faint">{KIND_LABEL[e.kind]}</span>
        </button>
      ))}
    </div>
  );
}
