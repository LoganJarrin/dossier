import { FileCode2, Quote } from "lucide-react";
import { cn } from "@/lib/utils";
import { anchorLabel, type CommentAnchor } from "./api";

/** `src/lib.rs:42` for code anchors, a one-line quote for text anchors. */
export function AnchorChip({ anchor, className }: { anchor: CommentAnchor | null; className?: string }) {
  const label = anchorLabel(anchor);
  if (!anchor || !label) return null;
  const isFile = !!anchor.file || (anchor.line != null && !anchor.quote);
  const Icon = isFile ? FileCode2 : Quote;
  return (
    <span
      title={anchor.quote && anchor.file ? anchor.quote : label}
      className={cn(
        "inline-flex max-w-full items-center gap-1 rounded border bg-muted/60 px-1.5 py-px text-[11.5px] text-muted-foreground",
        isFile ? "font-mono" : "italic",
        className,
      )}
    >
      <Icon className="size-3 shrink-0" />
      <span className="truncate">{isFile ? label : `“${label}”`}</span>
    </span>
  );
}
