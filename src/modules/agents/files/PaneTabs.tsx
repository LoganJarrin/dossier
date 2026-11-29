import { cn } from "@/lib/utils";

export type ThreadPane = "transcript" | "files";

const PANES: { id: ThreadPane; label: string }[] = [
  { id: "transcript", label: "Transcript" },
  { id: "files", label: "Files" },
];

/** Transcript or the worktree's files, under the thread header. */
export function PaneTabs({ pane, onChange }: { pane: ThreadPane; onChange: (p: ThreadPane) => void }) {
  return (
    <div role="tablist" className="flex items-center gap-1 border-b px-6 text-[12px]">
      {PANES.map((p) => (
        <button
          key={p.id}
          role="tab"
          aria-selected={pane === p.id}
          onClick={() => onChange(p.id)}
          className={cn(
            "-mb-px border-b-2 px-2 py-1.5",
            pane === p.id ? "border-foreground text-foreground" : "border-transparent text-muted-foreground hover:text-foreground",
          )}
        >
          {p.label}
        </button>
      ))}
    </div>
  );
}
