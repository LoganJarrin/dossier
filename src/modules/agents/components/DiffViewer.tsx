import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { ChevronDown, ChevronRight } from "lucide-react";
import { cn } from "@/lib/utils";
import type { FileDiff } from "../api";
import { initialOpen, linesOf, splitRows, type DiffLine, type DiffMatch } from "../diff/patch";
import { splitMatches } from "../transcript/find";

export { parsePatch, type DiffLine } from "../diff/patch";

const statusColor: Record<string, string> = {
  added: "text-done",
  untracked: "text-done",
  deleted: "text-failed",
  renamed: "text-running",
  modified: "text-muted-foreground",
};

export interface Anchor { file: string; line: number }

/** The find bar's state as the viewer needs it; `seq` changes on every step so the same match scrolls again. */
export interface DiffFind {
  query: string;
  match: DiffMatch | null;
  seq: number;
}

interface Props {
  files: FileDiff[];
  onLineClick?: (anchor: Anchor, text: string) => void;
  /** Lines that already carry comments, as "path:line". */
  marked?: Set<string>;
  selected?: Anchor | null;
  layout?: "unified" | "split";
  /** Files start collapsed. */
  collapsed?: boolean;
  find?: DiffFind | null;
  emptyText?: string;
}

/** `text` with the find query highlighted. */
function Highlight({ text, query }: { text: string; query: string }) {
  if (!query.trim()) return <>{text}</>;
  return (
    <>
      {splitMatches(text, query).map((p, i) => (p.hit ? <mark key={i} className="rounded-sm bg-needs/40 text-inherit">{p.text}</mark> : <span key={i}>{p.text}</span>))}
    </>
  );
}

type ElRef = (el: HTMLElement | null) => void;

interface FileProps {
  file: FileDiff;
  open: boolean;
  onToggle: () => void;
  layout: "unified" | "split";
  onLineClick?: Props["onLineClick"];
  marked?: Set<string>;
  selected?: Anchor | null;
  query: string;
  /** The current find match in this file: a row index, -1 for the path, null when it is elsewhere. */
  activeRow: number | null;
  activeEl: ElRef;
  headerRef: ElRef;
}

const ACTIVE = "outline outline-2 -outline-offset-2 outline-needs";

function rowClass(l: DiffLine | undefined) {
  return cn(l?.kind === "add" && "bg-done/10", l?.kind === "del" && "bg-failed/10");
}

function FileBlock({ file, open, onToggle, layout, onLineClick, marked, selected, query, activeRow, activeEl, headerRef }: FileProps) {
  const lines = open ? linesOf(file) : [];
  const lineNo = (l: DiffLine) => l.newNo ?? l.oldNo;
  const click = (l: DiffLine | undefined) => {
    if (!l || l.kind === "hunk" || l.kind === "meta") return;
    const n = lineNo(l);
    if (n !== null) onLineClick?.({ file: file.path, line: n }, l.text);
  };
  const isSel = (l: DiffLine | undefined) => !!(l && selected && selected.file === file.path && selected.line === lineNo(l));
  const isMarked = (l: DiffLine | undefined) => {
    const n = l ? lineNo(l) : null;
    return n !== null && !!marked?.has(`${file.path}:${n}`);
  };
  const clickable = onLineClick ? "cursor-pointer hover:brightness-110" : "";

  let body: ReactNode = null;
  if (open && file.binary) body = <p className="p-4 text-[12px] text-muted-foreground">Binary file.</p>;
  else if (open && file.truncated) body = <p className="p-4 text-[12px] text-muted-foreground">This file is too large to show inline. Open the worktree in your editor.</p>;
  else if (open && layout === "unified") {
    body = (
      <table className="w-full border-collapse font-mono text-[11.5px] leading-[18px]">
        <tbody>
          {lines.map((l, i) => (
            <tr
              key={i}
              ref={activeRow === i ? activeEl : undefined}
              onClick={() => click(l)}
              className={cn(rowClass(l), l.kind === "hunk" && "bg-muted/60 text-muted-foreground", isSel(l) && "outline outline-1 outline-ring", activeRow === i && ACTIVE, l.kind !== "hunk" && clickable)}
            >
              <td className="w-10 select-none pr-1 text-right text-faint tabular">{l.oldNo ?? ""}</td>
              <td className={cn("w-10 select-none pr-2 text-right tabular", isMarked(l) ? "text-needs" : "text-faint")}>
                {l.newNo ?? ""}{isMarked(l) ? "•" : ""}
              </td>
              <td className={cn("w-3 select-none", l.kind === "add" && "text-done", l.kind === "del" && "text-failed")}>
                {l.kind === "add" ? "+" : l.kind === "del" ? "−" : ""}
              </td>
              <td className="selectable pr-3 whitespace-pre">{l.kind === "hunk" ? l.text : <Highlight text={l.text} query={query} />}</td>
            </tr>
          ))}
        </tbody>
      </table>
    );
  } else if (open) {
    const side = (l: DiffLine | undefined, no: number | null) => [
      <td key="n" className={cn("w-10 select-none pr-2 text-right tabular", rowClass(l), isMarked(l) ? "text-needs" : "text-faint")}>{no ?? ""}{isMarked(l) ? "•" : ""}</td>,
      <td key="t" onClick={() => click(l)} className={cn("selectable overflow-hidden pr-3 whitespace-pre", rowClass(l), isSel(l) && "outline outline-1 outline-ring", l && clickable)}>
        {l ? <Highlight text={l.text} query={query} /> : null}
      </td>,
    ];
    body = (
      <table className="w-full table-fixed border-collapse font-mono text-[11.5px] leading-[18px]">
        <colgroup><col className="w-10" /><col /><col className="w-10" /><col /></colgroup>
        <tbody>
          {splitRows(lines).map((r, i) => {
            if (r.full !== null) {
              const active = activeRow === r.full;
              return (
                <tr key={i} ref={active ? activeEl : undefined} className={cn("bg-muted/60 text-muted-foreground", active && ACTIVE)}>
                  <td colSpan={4} className="selectable px-2 whitespace-pre">{lines[r.full].text}</td>
                </tr>
              );
            }
            const left = r.left !== null ? lines[r.left] : undefined;
            const right = r.right !== null ? lines[r.right] : undefined;
            const active = activeRow !== null && activeRow >= 0 && (activeRow === r.left || activeRow === r.right);
            return (
              <tr key={i} ref={active ? activeEl : undefined} className={cn(active && ACTIVE)}>
                {side(left, left?.oldNo ?? null)}
                {side(right, right?.newNo ?? null)}
              </tr>
            );
          })}
        </tbody>
      </table>
    );
  }

  return (
    <section className="border-b last:border-b-0">
      <button
        ref={(el) => {
          headerRef(el);
          if (activeRow === -1) activeEl(el);
        }}
        onClick={onToggle}
        className={cn("sticky top-0 z-10 flex w-full items-center gap-2 border-b bg-card px-3 py-1.5 text-left font-mono text-[11.5px] hover:bg-accent/40", activeRow === -1 && ACTIVE)}
        aria-expanded={open}
      >
        {open ? <ChevronDown className="size-3 shrink-0" /> : <ChevronRight className="size-3 shrink-0" />}
        <span className={cn("shrink-0", statusColor[file.status])}>{file.status}</span>
        <span className="truncate"><Highlight text={file.oldPath ? `${file.oldPath} → ${file.path}` : file.path} query={query} /></span>
        <span className="ml-auto shrink-0 tabular">
          <span className="text-done">+{file.insertions}</span> <span className="text-failed">−{file.deletions}</span>
        </span>
      </button>
      {body}
    </section>
  );
}

/**
 * Files stacked in one scrolling pane, each collapsible, with a file list
 * that jumps to them. A huge diff opens only its first files (see
 * `initialOpen`); a find hit in a closed file opens it.
 */
export function DiffViewer({ files, onLineClick, marked, selected, layout = "unified", collapsed = false, find, emptyText }: Props) {
  const [state, setState] = useState(() => ({ files, collapsed, open: initialOpen(files, collapsed) }));
  // Reset when the files or the default change; a fresh empty list (`data ?? []`) is no change.
  const filesChanged = state.files !== files && (files.length > 0 || state.files.length > 0);
  if (filesChanged || state.collapsed !== collapsed) setState({ files, collapsed, open: initialOpen(files, collapsed) });
  const open = state.open;
  const [active, setActive] = useState<string>(files[0]?.path ?? "");
  const headers = useRef(new Map<string, HTMLElement>());
  const activeRef = useRef<HTMLElement | null>(null);
  const activeEl = useCallback((el: HTMLElement | null) => {
    activeRef.current = el;
  }, []);
  const match = find?.match ?? null;
  const query = find?.query ?? "";
  const seq = find?.seq ?? 0;

  const setOpen = useCallback((path: string, value: boolean) => {
    setState((s) => {
      if (s.open.has(path) === value) return s;
      const next = new Set(s.open);
      if (value) next.add(path);
      else next.delete(path);
      return { ...s, open: next };
    });
  }, []);

  const needsOpen = match !== null && match.row !== null && !open.has(match.file);
  useEffect(() => {
    if (needsOpen && match) setOpen(match.file, true);
  }, [needsOpen, match, setOpen]);
  useEffect(() => {
    if (!match || needsOpen) return;
    setActive(match.file);
    const id = requestAnimationFrame(() => activeRef.current?.scrollIntoView({ block: "center" }));
    return () => cancelAnimationFrame(id);
  }, [match, seq, needsOpen]);

  if (files.length === 0) return <p className="py-6 text-center text-[12.5px] text-muted-foreground">{emptyText ?? "No changes against the base branch."}</p>;

  const jump = (path: string) => {
    setActive(path);
    setOpen(path, true);
    requestAnimationFrame(() => headers.current.get(path)?.scrollIntoView({ block: "start" }));
  };

  return (
    <div className="flex h-full min-h-0 gap-3">
      <ul className="w-56 shrink-0 space-y-px overflow-y-auto text-[12px]">
        {files.map((f) => (
          <li key={f.path}>
            <button
              onClick={() => jump(f.path)}
              className={cn("flex w-full items-center gap-2 rounded px-2 py-1 text-left hover:bg-accent/60", f.path === active && "bg-accent")}
              title={f.path}
            >
              <span className={cn("w-3 shrink-0 font-mono text-[10.5px] uppercase", statusColor[f.status])}>{f.status[0]}</span>
              <span className="truncate font-mono">{f.path.split("/").pop()}</span>
              <span className="ml-auto shrink-0 font-mono text-[10.5px] tabular">
                <span className="text-done">+{f.insertions}</span> <span className="text-failed">−{f.deletions}</span>
              </span>
            </button>
          </li>
        ))}
      </ul>
      <div className="min-w-0 flex-1 overflow-auto rounded-md border bg-card/40">
        {files.map((f) => (
          <FileBlock
            key={f.path}
            file={f}
            open={open.has(f.path)}
            onToggle={() => setOpen(f.path, !open.has(f.path))}
            layout={layout}
            onLineClick={onLineClick}
            marked={marked}
            selected={selected}
            query={query}
            activeRow={match && match.file === f.path ? (match.row ?? -1) : null}
            activeEl={activeEl}
            headerRef={(el) => {
              if (el) headers.current.set(f.path, el);
              else headers.current.delete(f.path);
            }}
          />
        ))}
      </div>
    </div>
  );
}
