import { useRef } from "react";
import { FileText, Paperclip, X } from "lucide-react";
import { Button } from "@/components/ui/button";
import { formatSize, isImage, type Attachment } from "./attachments";

/** The attachments waiting to go with the message, each removable. */
export function AttachmentChips({ items, onRemove }: { items: readonly Attachment[]; onRemove: (id: string) => void }) {
  if (items.length === 0) return null;
  return (
    <ul className="flex flex-wrap gap-1.5 px-1 pb-1.5" aria-label="Attachments">
      {items.map((a) => (
        <li key={a.id} className="flex max-w-[220px] items-center gap-1.5 rounded-md border bg-background/60 py-0.5 pr-0.5 pl-1 text-[11.5px]">
          {isImage(a) ? (
            <img src={`data:${a.type};base64,${a.data}`} alt="" className="size-5 rounded-sm object-cover" />
          ) : (
            <FileText className="size-3.5 shrink-0 text-muted-foreground" />
          )}
          <span className="truncate" title={a.name}>{a.name}</span>
          <span className="shrink-0 text-faint">{formatSize(a.size)}</span>
          <button type="button" onClick={() => onRemove(a.id)} className="rounded p-0.5 text-muted-foreground hover:bg-accent hover:text-foreground" aria-label={`Remove ${a.name}`} title="Remove">
            <X className="size-3" />
          </button>
        </li>
      ))}
    </ul>
  );
}

/** Paperclip button with a hidden file input. */
export function AttachButton({ onFiles, className }: { onFiles: (files: File[]) => void; className?: string }) {
  const input = useRef<HTMLInputElement>(null);
  return (
    <>
      <input
        ref={input}
        type="file"
        multiple
        hidden
        onChange={(e) => {
          onFiles(Array.from(e.target.files ?? []));
          e.target.value = "";
        }}
      />
      <Button type="button" size="icon-sm" variant="ghost" className={className} onClick={() => input.current?.click()} aria-label="Attach files" title="Attach images or files (or paste / drop them)">
        <Paperclip />
      </Button>
    </>
  );
}
