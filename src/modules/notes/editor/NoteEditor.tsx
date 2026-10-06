import { useCallback, useEffect, useMemo, useRef } from "react";
import type { PartialBlock } from "@blocknote/core";
import { useCreateBlockNote } from "@blocknote/react";
import { BlockNoteView } from "@blocknote/shadcn";
import "@blocknote/shadcn/style.css";
import "./editor.css";
import { toast } from "sonner";
import { useIsDark } from "../useIsDark";

/** Images are stored inline as data URLs (see hand-back notes); keep them small. */
const MAX_IMAGE_BYTES = 2 * 1024 * 1024;
const AUTOSAVE_MS = 600;
/** After a failed save, try again this long after (until it works or the page closes). */
const RETRY_MS = 5000;

/** Where the editor's saving stands: nothing unsaved, a save running, or the last save failed. */
export type SaveStatus = "saved" | "saving" | "failed";

export interface EditorHandle {
  toMarkdown: () => string;
  flush: () => void;
  /** Edits not yet saved (typed, or a failed save waiting to retry). */
  isDirty: () => boolean;
  /** Add blocks at the end of the open document, keeping the cursor and any unsaved typing. */
  append: (blocks: unknown[]) => void;
}

interface NoteEditorProps {
  contentJson: string;
  editable: boolean;
  onSave: (contentJson: string) => Promise<unknown>;
  onReady?: (handle: EditorHandle | null) => void;
  onStatus?: (status: SaveStatus) => void;
}

function parseContent(json: string): PartialBlock[] | undefined {
  try {
    const v = JSON.parse(json) as unknown;
    // BlockNote rejects an empty initialContent array.
    return Array.isArray(v) && v.length > 0 ? (v as PartialBlock[]) : undefined;
  } catch {
    return undefined;
  }
}

function readAsDataUrl(file: File): Promise<string> {
  if (file.size > MAX_IMAGE_BYTES) {
    const msg = "Images up to 2 MB can be added to a note.";
    toast.error(msg);
    return Promise.reject(new Error(msg));
  }
  return new Promise((resolve, reject) => {
    const r = new FileReader();
    r.onload = () => resolve(String(r.result));
    r.onerror = () => reject(r.error ?? new Error("Could not read the file."));
    r.readAsDataURL(file);
  });
}

/**
 * BlockNote editor for one page. Remount it (a new `key`) to show another
 * document; it reads `contentJson` once and then owns the document, saving
 * 600 ms after the last change and immediately on blur or unmount.
 */
export default function NoteEditor({ contentJson, editable, onSave, onReady, onStatus }: NoteEditorProps) {
  const isDark = useIsDark();
  // Read once per mount; the editor owns the document afterwards.
  const initialContent = useMemo(() => parseContent(contentJson), []);
  const editor = useCreateBlockNote({
    initialContent,
    uploadFile: readAsDataUrl,
    pasteHandler: ({ defaultPasteHandler }) => defaultPasteHandler({ plainTextAsMarkdown: true }),
  });

  const saveRef = useRef(onSave);
  saveRef.current = onSave;
  const statusRef = useRef(onStatus);
  statusRef.current = onStatus;
  const timer = useRef<number | null>(null);
  const dirty = useRef(false);
  // Bumped on every edit, so a failed save knows whether newer edits exist.
  const revision = useRef(0);

  const schedule = useCallback((ms: number, run: () => void) => {
    if (timer.current !== null) window.clearTimeout(timer.current);
    timer.current = window.setTimeout(run, ms);
  }, []);

  const flush = useCallback(() => {
    if (timer.current !== null) window.clearTimeout(timer.current);
    timer.current = null;
    if (!dirty.current) return;
    dirty.current = false;
    const rev = revision.current;
    let saving: Promise<unknown>;
    try {
      const doc = editor.document;
      saving = saveRef.current(JSON.stringify(doc));
    } catch (e) {
      console.error("notes: could not serialise the document", e);
      return;
    }
    statusRef.current?.("saving");
    saving.then(
      () => {
        if (!dirty.current && revision.current === rev) statusRef.current?.("saved");
      },
      () => {
        // Keep the edit unsaved and try again; the latest document is sent then.
        dirty.current = true;
        statusRef.current?.("failed");
        if (timer.current === null) schedule(RETRY_MS, flush);
      },
    );
  }, [editor, schedule]);

  const onChange = useCallback(() => {
    dirty.current = true;
    revision.current += 1;
    schedule(AUTOSAVE_MS, flush);
  }, [flush, schedule]);

  useEffect(() => {
    const onHide = () => document.visibilityState === "hidden" && flush();
    document.addEventListener("visibilitychange", onHide);
    window.addEventListener("beforeunload", flush);
    return () => {
      document.removeEventListener("visibilitychange", onHide);
      window.removeEventListener("beforeunload", flush);
      flush();
    };
  }, [flush]);

  useEffect(() => {
    onReady?.({
      toMarkdown: () => editor.blocksToMarkdownLossy(editor.document),
      flush,
      isDirty: () => dirty.current,
      append: (blocks) => {
        const last = editor.document[editor.document.length - 1];
        if (last) editor.insertBlocks(blocks as Parameters<typeof editor.insertBlocks>[0], last, "after");
        else editor.replaceBlocks(editor.document, blocks as Parameters<typeof editor.replaceBlocks>[1]);
      },
    });
    return () => onReady?.(null);
  }, [editor, flush, onReady]);

  return (
    <div className="dossier-editor selectable" onBlur={flush}>
      <BlockNoteView
        editor={editor}
        editable={editable}
        theme={isDark ? "dark" : "light"}
        onChange={onChange}
      />
    </div>
  );
}
