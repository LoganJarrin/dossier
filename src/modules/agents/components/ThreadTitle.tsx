import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { useUpdateThread } from "../hooks";

/** Mirrors thread_title::MAX_TITLE_CHARS. */
export const MAX_TITLE_CHARS = 120;

/** True while the owner is typing somewhere or a menu/dialog has the keyboard. */
function keyboardBusy(e: globalThis.KeyboardEvent): boolean {
  if (e.defaultPrevented || e.isComposing) return true;
  const el = e.target as HTMLElement | null;
  if (el && (el.isContentEditable || ["INPUT", "TEXTAREA", "SELECT"].includes(el.tagName))) return true;
  return !!document.querySelector('[role="dialog"][data-state="open"], [role="menu"][data-state="open"], [role="listbox"][data-state="open"]');
}

/**
 * The thread page's title: click it (or press F2 while nothing is being
 * typed) to rename inline. Enter or leaving the field saves; Esc cancels.
 */
export function ThreadTitle({ threadId, title }: { threadId: string; title: string }) {
  const update = useUpdateThread(threadId);
  const [draft, setDraft] = useState<string | null>(null);
  const settled = useRef(false);

  const begin = () => {
    settled.current = false;
    setDraft(title);
  };

  useEffect(() => {
    const onKey = (e: globalThis.KeyboardEvent) => {
      if (e.key !== "F2" || e.metaKey || e.ctrlKey || e.altKey || keyboardBusy(e)) return;
      e.preventDefault();
      settled.current = false;
      setDraft(title);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [title]);

  const finish = (save: boolean) => {
    if (settled.current || draft === null) return;
    settled.current = true;
    const next = draft.trim();
    setDraft(null);
    if (save && next && next !== title) update.mutate({ title: next });
  };

  const onKey = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.nativeEvent.isComposing) return;
    if (e.key === "Enter") {
      e.preventDefault();
      finish(true);
    } else if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      finish(false);
    }
  };

  if (draft !== null) {
    return (
      <input
        autoFocus
        value={draft}
        maxLength={MAX_TITLE_CHARS}
        onChange={(e) => setDraft(e.target.value)}
        onKeyDown={onKey}
        onBlur={() => finish(true)}
        onFocus={(e) => e.currentTarget.select()}
        aria-label="Thread title"
        className="h-7 w-[min(520px,50vw)] rounded-md border border-input bg-transparent px-1.5 text-[15px] font-medium outline-none focus-visible:border-ring focus-visible:ring-2 focus-visible:ring-ring/40"
      />
    );
  }
  return (
    <button
      type="button"
      onClick={begin}
      title="Rename (F2)"
      className="-mx-1.5 max-w-[50vw] cursor-text truncate rounded-md px-1.5 py-0.5 text-left hover:bg-accent/50"
    >
      {update.isPending && update.variables?.title ? update.variables.title : title}
    </button>
  );
}
