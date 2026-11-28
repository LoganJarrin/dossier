import { useEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";
import { ChevronDown, ChevronUp, X } from "lucide-react";
import { Button } from "@/components/ui/button";
import type { Run } from "../api";
import { findHits, wrapIndex } from "./find";
import { useLoadedTranscripts } from "./query";
import type { TranscriptFind } from "./Transcript";

/**
 * Find in thread: ⌘F opens it, over the items already loaded (it never
 * fetches). The current match starts at the newest and is scrolled to by
 * the transcript that holds it. Subscribes to the transcripts only while
 * open, so a streaming run does not redraw the page otherwise.
 */
export function useThreadFind(runs: readonly Run[]) {
  const [open, setOpen] = useState(false);
  const [query, setQueryState] = useState("");
  /** -1 means the newest match. */
  const [active, setActive] = useState(-1);
  const [seq, setSeq] = useState(0);
  const inputRef = useRef<HTMLInputElement>(null);
  const runIds = useMemo(() => (open ? runs.map((r) => r.id) : []), [open, runs]);
  const transcripts = useLoadedTranscripts(runIds);

  const hits = useMemo(
    () => (open ? findHits(runIds.map((runId, i) => ({ runId, items: transcripts[i]?.items ?? [] })), query) : []),
    [open, runIds, transcripts, query],
  );
  const index = hits.length ? (active < 0 ? hits.length - 1 : Math.min(active, hits.length - 1)) : -1;
  const hitRun = index >= 0 ? hits[index].runId : null;
  const hitItem = index >= 0 ? hits[index].itemId : null;
  const q = query.trim();
  // Kept as the same object while the match stays put, so streaming items do not redraw the row that holds it.
  const focus = useMemo<(TranscriptFind & { runId: number }) | null>(
    () => (hitRun !== null && hitItem !== null ? { runId: hitRun, itemId: hitItem, query: q, seq } : null),
    [hitRun, hitItem, q, seq],
  );

  useEffect(() => {
    const onKey = (e: globalThis.KeyboardEvent) => {
      if (e.key.toLowerCase() !== "f" || !(e.metaKey || e.ctrlKey) || e.shiftKey || e.altKey) return;
      e.preventDefault();
      setOpen(true);
      requestAnimationFrame(() => inputRef.current?.select());
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const setQuery = (v: string) => {
    setQueryState(v);
    setActive(-1);
    setSeq((s) => s + 1);
  };
  const step = (dir: 1 | -1) => {
    if (!hits.length) return;
    setActive(wrapIndex(index + dir, hits.length));
    setSeq((s) => s + 1);
  };
  const close = () => {
    setOpen(false);
    setQueryState("");
    setActive(-1);
  };
  const unopened = open && transcripts.some((t) => t === undefined);
  const older = open && transcripts.some((t) => t?.hasMore);
  return { open, query, setQuery, step, close, inputRef, focus, count: hits.length, index, unopened, older };
}

export type ThreadFind = ReturnType<typeof useThreadFind>;

/** The bar under the thread header: query, match count, previous/next, and a note when older items are not loaded. */
export function FindBar({ find }: { find: ThreadFind }) {
  const onInputKey = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.key !== "Enter") return;
    e.preventDefault();
    find.step(e.shiftKey ? -1 : 1);
  };
  const onBarKey = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.key !== "Escape") return;
    e.preventDefault();
    find.close();
  };
  const note = find.older ? "Load earlier to search older messages." : find.unopened ? "Open earlier runs to search them." : null;
  return (
    <div className="border-b bg-background" onKeyDown={onBarKey}>
      <div className="mx-auto flex max-w-[820px] items-center gap-2 px-6 py-1.5 text-[12px]">
        <input
          ref={find.inputRef}
          autoFocus
          value={find.query}
          onChange={(e) => find.setQuery(e.target.value)}
          onKeyDown={onInputKey}
          placeholder="Find in thread"
          aria-label="Find in thread"
          className="h-7 min-w-0 flex-1 rounded-md border bg-card px-2 text-[12.5px] outline-none focus-visible:ring-1 focus-visible:ring-ring"
        />
        <span className="tabular shrink-0 text-muted-foreground">
          {find.query.trim() ? (find.count ? `${find.index + 1} of ${find.count}` : "No matches") : ""}
        </span>
        <Button size="icon-sm" variant="ghost" onClick={() => find.step(-1)} disabled={!find.count} aria-label="Previous match" title="Previous (⇧↵)"><ChevronUp /></Button>
        <Button size="icon-sm" variant="ghost" onClick={() => find.step(1)} disabled={!find.count} aria-label="Next match" title="Next (↵)"><ChevronDown /></Button>
        <Button size="icon-sm" variant="ghost" onClick={find.close} aria-label="Close find" title="Close (Esc)"><X /></Button>
      </div>
      {note && <p className="mx-auto max-w-[820px] px-6 pb-1.5 text-[11px] text-muted-foreground">{note}</p>}
    </div>
  );
}
