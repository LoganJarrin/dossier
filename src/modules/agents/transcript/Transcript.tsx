import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import type { Item } from "../api";
import { deriveRows, EMPTY_ROWS, rowHolds, visibleRows, type Row, type Rows, type ToolVisibility } from "./rows";
import { useLoadEarlier, useTranscript } from "./query";
import { RowView, type FindHighlight, type ToolGroupUi } from "./TranscriptRows";
import { useOffsetWithin } from "./scroll";

const NO_FULL: ReadonlySet<string> = new Set();
const CLOSED: ToolGroupUi = { open: false, expandedId: null, full: NO_FULL };

/** First-guess heights in px; rows are measured once drawn. */
function estimate(row: Row<Item> | undefined): number {
  if (!row) return 24;
  switch (row.type) {
    case "user": return 40 + Math.floor((row.items[0].text?.length ?? 0) / 90) * 20;
    case "text": return 24 * Math.max(1, Math.ceil(row.text.length / 100));
    case "tools": return 44;
    case "plan": return 160;
    default: return 18;
  }
}

/** Which tool groups are open, which call in each is expanded, which outputs are shown in full; kept above the virtual list so scrolling a row away keeps it. */
interface ToolUiState {
  open: ReadonlySet<string>;
  expanded: ReadonlyMap<string, string>;
  full: ReadonlySet<string>;
}

function useToolUi() {
  const [ui, setUi] = useState<ToolUiState>({ open: new Set(), expanded: new Map(), full: NO_FULL });
  const onToggle = useCallback((key: string) => {
    setUi((u) => {
      const open = new Set(u.open);
      if (!open.delete(key)) open.add(key);
      return { ...u, open };
    });
  }, []);
  const onExpand = useCallback((key: string, itemId: string) => {
    setUi((u) => {
      const expanded = new Map(u.expanded);
      if (expanded.get(key) === itemId) expanded.delete(key);
      else expanded.set(key, itemId);
      return { ...u, expanded };
    });
  }, []);
  const onShowFull = useCallback((itemId: string) => {
    setUi((u) => ({ ...u, full: new Set(u.full).add(itemId) }));
  }, []);
  return { ui, onToggle, onExpand, onShowFull };
}

/** Group ui objects that keep their identity while nothing about the group changed, so its memoised row skips. */
function useGroupUi(ui: ToolUiState) {
  const memo = useRef(new Map<string, ToolGroupUi>());
  return useCallback(
    (key: string): ToolGroupUi => {
      const open = ui.open.has(key);
      const expandedId = ui.expanded.get(key) ?? null;
      if (!open && expandedId === null) return CLOSED;
      const prev = memo.current.get(key);
      if (prev && prev.open === open && prev.expandedId === expandedId && prev.full === ui.full) return prev;
      const next = { open, expandedId, full: ui.full };
      memo.current.set(key, next);
      return next;
    },
    [ui],
  );
}

interface Props {
  runId: number;
  live: boolean;
  /** The page's scroller; the list is virtualised against it. */
  scrollEl: HTMLElement | null;
  onQuote?: (quote: string) => void;
  /** Tool-call visibility; all by default. */
  visibility?: ToolVisibility;
  /** The find bar's current match when it is in this run; `seq` changes each time it should be scrolled to. */
  find?: TranscriptFind | null;
}

export interface TranscriptFind extends FindHighlight {
  seq: number;
}

const holds = (row: Row<Item>, itemId: string) => rowHolds(row, itemId);

/** A run's transcript from its items: virtualised rows, "Load earlier" at the top, and a working line while live. */
export function Transcript({ runId, live, scrollEl, onQuote, visibility = "all", find = null }: Props) {
  const q = useTranscript(runId);
  const t = q.data;
  const prevRows = useRef<Rows<Item>>(EMPTY_ROWS);
  const { rows: allRows } = useMemo(() => {
    const next = deriveRows(t?.items ?? [], prevRows.current);
    prevRows.current = next;
    return next;
  }, [t?.items]);
  const rows = useMemo(() => visibleRows(allRows, visibility), [allRows, visibility]);
  const latestPlanKey = useMemo(() => {
    for (let i = allRows.length - 1; i >= 0; i--) if (allRows[i].type === "plan") return allRows[i].key;
    return null;
  }, [allRows]);
  const { ui, onToggle, onExpand, onShowFull } = useToolUi();
  const groupUi = useGroupUi(ui);

  const listRef = useRef<HTMLDivElement>(null);
  const scrollMargin = useOffsetWithin(listRef, scrollEl);
  const getItemKey = useCallback((i: number) => rows[i]?.key ?? i, [rows]);
  const v = useVirtualizer({
    count: rows.length,
    getScrollElement: () => scrollEl,
    estimateSize: (i) => estimate(rows[i]),
    getItemKey,
    overscan: 6,
    gap: 8,
    scrollMargin,
  });

  // Scroll to a find match once per `seq`; the row may only appear after the run's items load.
  const scrolledSeq = useRef<number | null>(null);
  useEffect(() => {
    if (!find || scrolledSeq.current === find.seq) return;
    const i = rows.findIndex((r) => holds(r, find.itemId));
    if (i < 0) return;
    scrolledSeq.current = find.seq;
    v.scrollToIndex(i, { align: "center" });
  }, [find, rows, v]);

  // "Load earlier" keeps the rows on screen where they were: restore the distance from the bottom once the page lands.
  const { load, loading } = useLoadEarlier(runId);
  const anchor = useRef<number | null>(null);
  const loadEarlier = async () => {
    if (!scrollEl) return;
    anchor.current = scrollEl.scrollHeight - scrollEl.scrollTop;
    if (!(await load())) anchor.current = null;
  };
  useLayoutEffect(() => {
    if (anchor.current === null || !scrollEl) return;
    scrollEl.scrollTop = scrollEl.scrollHeight - anchor.current;
    anchor.current = null;
  }, [t?.oldestOrdinal, scrollEl]);

  return (
    <div className="space-y-2">
      {t?.hasMore && (
        <button onClick={loadEarlier} disabled={loading} className="w-full text-center text-[12px] text-muted-foreground hover:text-foreground disabled:opacity-60">
          {loading ? "Loading…" : "Load earlier"}
        </button>
      )}
      <div ref={listRef} className="relative w-full" style={{ height: v.getTotalSize() }}>
        {v.getVirtualItems().map((vi) => {
          const row = rows[vi.index];
          if (!row) return null;
          return (
            <div
              key={vi.key}
              data-index={vi.index}
              ref={v.measureElement}
              className="absolute top-0 left-0 w-full"
              style={{ transform: `translateY(${vi.start - v.options.scrollMargin}px)` }}
            >
              <RowView
                row={row}
                runId={runId}
                live={live}
                toolUi={row.type === "tools" ? groupUi(row.key) : CLOSED}
                onToggle={onToggle}
                onExpand={onExpand}
                onShowFull={onShowFull}
                onQuote={onQuote}
                highlight={find && holds(row, find.itemId) ? find : undefined}
                latestPlan={row.type === "plan" && row.key === latestPlanKey}
              />
            </div>
          );
        })}
      </div>
      {live && rows[rows.length - 1]?.type !== "tools" && (
        <p className="text-[12px] text-muted-foreground"><span className="animate-pulse">●</span> Claude is working</p>
      )}
    </div>
  );
}
