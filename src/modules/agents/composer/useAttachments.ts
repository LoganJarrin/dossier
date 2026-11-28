import { useCallback, useState, type ClipboardEvent, type DragEvent } from "react";
import { toast } from "sonner";
import { isLargePaste, MAX_ATTACHMENTS, payload, readFile, refusal, textAttachment, type Attachment } from "./attachments";

/** A composer's attachments: paste (files, or text over 32 KB), drop, pick; chips remove them. */
export function useAttachments() {
  const [items, setItems] = useState<Attachment[]>([]);
  const [dragging, setDragging] = useState(false);

  const add = useCallback(async (files: File[]) => {
    const room = MAX_ATTACHMENTS - items.length;
    if (files.length > room) toast.error(`Attach at most ${MAX_ATTACHMENTS} files to one message`);
    const ok: File[] = [];
    for (const f of files.slice(0, Math.max(room, 0))) {
      const why = refusal(f);
      if (why) toast.error(why);
      else ok.push(f);
    }
    if (ok.length === 0) return;
    try {
      const read = await Promise.all(ok.map(readFile));
      setItems((prev) => [...prev, ...read].slice(0, MAX_ATTACHMENTS));
    } catch (e) {
      toast.error(`Could not read the file: ${e instanceof Error ? e.message : String(e)}`);
    }
  }, [items.length]);

  const onPaste = useCallback((e: ClipboardEvent<HTMLTextAreaElement>) => {
    const files = Array.from(e.clipboardData.files);
    if (files.length > 0) {
      e.preventDefault();
      void add(files);
      return;
    }
    const text = e.clipboardData.getData("text/plain");
    if (text && isLargePaste(text)) {
      e.preventDefault();
      if (items.length >= MAX_ATTACHMENTS) {
        toast.error(`Attach at most ${MAX_ATTACHMENTS} files to one message`);
        return;
      }
      setItems((prev) => [...prev, textAttachment(text, prev.filter((a) => a.name.startsWith("pasted-text")).length + 1)]);
      toast.message("Large paste attached as a text file");
    }
  }, [add, items.length]);

  const hasFiles = (e: DragEvent) => Array.from(e.dataTransfer.types).includes("Files");
  const dropProps = {
    onDragOver: (e: DragEvent<HTMLElement>) => {
      if (!hasFiles(e)) return;
      e.preventDefault();
      setDragging(true);
    },
    onDragLeave: (e: DragEvent<HTMLElement>) => {
      if (!e.currentTarget.contains(e.relatedTarget as Node | null)) setDragging(false);
    },
    onDrop: (e: DragEvent<HTMLElement>) => {
      setDragging(false);
      if (!hasFiles(e)) return;
      e.preventDefault();
      void add(Array.from(e.dataTransfer.files));
    },
  };

  const remove = useCallback((id: string) => setItems((prev) => prev.filter((a) => a.id !== id)), []);
  const clear = useCallback(() => setItems([]), []);

  return { items, add, remove, clear, onPaste, dropProps, dragging, payload: () => payload(items) };
}
