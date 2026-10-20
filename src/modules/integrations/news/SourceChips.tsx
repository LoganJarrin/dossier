import { MessageSquare } from "lucide-react";
import { cn } from "@/lib/utils";
import { type ResearchSource } from "../api";
import { openExternal } from "@/lib/open";

const chip =
  "inline-flex items-center gap-1.5 rounded-full border px-2 py-0.5 text-[11.5px] text-muted-foreground hover:bg-accent hover:text-foreground";

export function SourceChips({ sources }: { sources: ResearchSource[] }) {
  const coverage = sources.filter((s) => s.role !== "discussion");
  const discussion = sources.filter((s) => s.role === "discussion");
  return (
    <div className="flex flex-wrap items-center gap-1.5">
      {coverage.map((s) => (
        <button key={s.url} onClick={() => openExternal(s.url)} className={chip} title={s.url}>
          {s.name}
          {s.kind === "official_lab" && (
            <span className="rounded-sm bg-done/15 px-1 text-[10px] font-medium uppercase tracking-wide text-done">
              official
            </span>
          )}
          {s.note && <span className="text-[10.5px] text-faint">{s.note.split(",")[0]}</span>}
        </button>
      ))}
      {discussion.map((s) => (
        <button
          key={s.url}
          onClick={() => openExternal(s.url)}
          className={cn(chip, "border-dashed")}
          title="Discussion thread, not a source"
        >
          <MessageSquare className="size-3" />
          {s.name}
          {s.points != null && <span className="tabular">{s.points} points</span>}
          <span className="text-[10.5px] text-faint">discussion</span>
        </button>
      ))}
    </div>
  );
}
