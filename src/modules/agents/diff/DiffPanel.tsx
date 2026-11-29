import { useEffect, useMemo, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { ChevronDown, ChevronUp, Search, X } from "lucide-react";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";
import type { FileDiff, Thread } from "../api";
import { useDiffSource, useRunDiff, useThreadCommits } from "../hooks";
import { DiffViewer, type Anchor, type DiffFind } from "../components/DiffViewer";
import { findInDiff } from "./patch";
import { loadDiffSettings, saveDiffSettings, type DiffSettings } from "./settings";
import { wrapIndex } from "../transcript/find";

type SourceKind = "run" | "uncommitted" | "branch" | "commit";

const EMPTY: FileDiff[] = [];

const SOURCES: { kind: SourceKind; label: string; title: string }[] = [
  { kind: "run", label: "This run", title: "What this run changed, between its start and end checkpoints" },
  { kind: "uncommitted", label: "Uncommitted", title: "The worktree against HEAD, untracked files included" },
  { kind: "branch", label: "Branch", title: "Everything since the branch left its base" },
  { kind: "commit", label: "Commit", title: "One commit on the branch" },
];

const EMPTY_TEXT: Record<SourceKind, string> = {
  run: "This run changed no files.",
  uncommitted: "No uncommitted changes.",
  branch: "No changes against the base branch.",
  commit: "This commit changed no files.",
};

interface Props {
  thread: Thread;
  /** Opened from a run: "This run" is offered and starts selected. */
  runId?: number | null;
  /** Settings are kept per viewer ("review", "thread"). */
  viewer: string;
  onLineClick?: (anchor: Anchor, text: string) => void;
  marked?: Set<string>;
  selected?: Anchor | null;
}

function useStoredSettings(viewer: string) {
  const [settings, setSettings] = useState<DiffSettings>(() => loadDiffSettings(viewer));
  const update = (patch: Partial<DiffSettings>) =>
    setSettings((s) => {
      const next = { ...s, ...patch };
      saveDiffSettings(viewer, next);
      return next;
    });
  return [settings, update] as const;
}

/** Find in diff: ⌘F while the panel is shown, matches in paths and lines, Enter / ⇧Enter to step. */
function useDiffFind(files: FileDiff[]) {
  const [open, setOpen] = useState(false);
  const [query, setQueryState] = useState("");
  const [active, setActive] = useState(0);
  const [seq, setSeq] = useState(0);
  const inputRef = useRef<HTMLInputElement>(null);
  const matches = useMemo(() => (open ? findInDiff(files, query) : []), [open, files, query]);
  const index = matches.length ? Math.min(active, matches.length - 1) : -1;
  const view: DiffFind | null = open && query.trim() ? { query: query.trim(), match: index >= 0 ? matches[index] : null, seq } : null;
  const show = () => {
    setOpen(true);
    requestAnimationFrame(() => inputRef.current?.select());
  };
  // ⌘F belongs to the diff while it is on screen, wherever focus is; the
  // capture phase runs before the thread page's own find listener.
  useEffect(() => {
    const onKey = (e: globalThis.KeyboardEvent) => {
      if (e.key.toLowerCase() !== "f" || !(e.metaKey || e.ctrlKey) || e.shiftKey || e.altKey) return;
      e.preventDefault();
      e.stopPropagation();
      setOpen(true);
      requestAnimationFrame(() => inputRef.current?.select());
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, []);
  return {
    open,
    query,
    inputRef,
    view,
    count: matches.length,
    index,
    show,
    setQuery: (v: string) => {
      setQueryState(v);
      setActive(0);
      setSeq((s) => s + 1);
    },
    step: (dir: 1 | -1) => {
      if (!matches.length) return;
      setActive(wrapIndex(index + dir, matches.length));
      setSeq((s) => s + 1);
    },
    close: () => {
      setOpen(false);
      setQueryState("");
      setActive(0);
    },
  };
}

function Toggle({ on, onClick, children, title }: { on: boolean; onClick: () => void; children: ReactNode; title?: string }) {
  return (
    <button
      type="button"
      onClick={onClick}
      title={title}
      aria-pressed={on}
      className={cn("rounded px-2 py-0.5 text-[11.5px]", on ? "bg-accent text-foreground" : "text-muted-foreground hover:bg-accent/50")}
    >
      {children}
    </button>
  );
}

/**
 * The diff pane: source picker (this run, uncommitted, branch, one commit),
 * per-viewer settings (split or unified, hide whitespace, collapse files)
 * and find in diff, over the shared DiffViewer.
 */
export function DiffPanel({ thread, runId = null, viewer, onLineClick, marked, selected }: Props) {
  const [settings, update] = useStoredSettings(viewer);
  const ws = settings.ignoreWhitespace;
  const [picked, setPicked] = useState<SourceKind | null>(null);
  const [sha, setSha] = useState<string | null>(null);

  const runDiff = useRunDiff(thread.id, runId !== null && (picked === null || picked === "run") ? runId : null, ws);
  // Opened from a run without a checkpoint (an older run): show the branch instead.
  const fellBack = picked === null && runId !== null && runDiff.data?.available === false;
  const kind: SourceKind = picked ?? (runId !== null && !fellBack ? "run" : "branch");

  const commits = useThreadCommits(thread.id, kind === "commit");
  const commitSha = kind === "commit" ? (sha ?? commits.data?.[0]?.sha ?? null) : null;
  const source = useDiffSource(thread.id, kind === "run" ? null : kind, commitSha, ws);

  const files = useMemo(() => {
    if (kind === "run") return runDiff.data?.available ? runDiff.data.files : EMPTY;
    return source.data ?? EMPTY;
  }, [kind, runDiff.data, source.data]);
  const pending = kind === "run" ? runDiff.isPending : kind === "commit" && commitSha === null ? commits.isPending : source.isPending;
  const error = kind === "run" ? runDiff.error : kind === "commit" ? source.error ?? commits.error : source.error;
  const find = useDiffFind(files);

  const onFindKey = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.key === "Enter") {
      e.preventDefault();
      find.step(e.shiftKey ? -1 : 1);
    } else if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      find.close();
    }
  };

  const sources = SOURCES.filter((s) => s.kind !== "run" || runId !== null);
  let note: string | null = null;
  if (fellBack) note = `${runDiff.data?.reason ?? "No checkpoint for this run."} Showing the branch.`;
  else if (kind === "run" && runDiff.data?.available === false) note = runDiff.data.reason ?? "No checkpoint for this run.";
  else if (kind === "run" && runDiff.data?.live) note = "The run is still going: compared with the worktree now.";

  return (
    <div className="flex h-full min-h-0 flex-col gap-2">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
        <div className="flex items-center gap-0.5 rounded-md border p-0.5" role="group" aria-label="Diff source">
          {sources.map((s) => (
            <Toggle key={s.kind} on={kind === s.kind} title={s.title} onClick={() => setPicked(s.kind)}>{s.label}</Toggle>
          ))}
        </div>
        {kind === "commit" && (
          <select
            aria-label="Commit"
            value={commitSha ?? ""}
            onChange={(e) => setSha(e.target.value || null)}
            disabled={!commits.data?.length}
            className="h-7 max-w-[320px] min-w-0 truncate rounded-md border bg-card px-2 font-mono text-[11.5px]"
          >
            {!commits.data?.length && <option value="">{commits.isPending ? "Loading commits…" : "No commits since the base"}</option>}
            {commits.data?.map((c) => (
              <option key={c.sha} value={c.sha}>{c.sha.slice(0, 7)} {c.subject}</option>
            ))}
          </select>
        )}
        <div className="ml-auto flex items-center gap-0.5">
          <Toggle on={settings.layout === "split"} onClick={() => update({ layout: settings.layout === "split" ? "unified" : "split" })} title="Side by side">Split</Toggle>
          <Toggle on={ws} onClick={() => update({ ignoreWhitespace: !ws })} title="Hide whitespace-only changes (git diff -w)">Hide whitespace</Toggle>
          <Toggle on={settings.collapsed} onClick={() => update({ collapsed: !settings.collapsed })} title="Files start collapsed">Collapse files</Toggle>
          <Button size="icon-sm" variant="ghost" onClick={find.show} aria-label="Find in diff" title="Find in diff (⌘F)"><Search /></Button>
        </div>
      </div>
      {find.open && (
        <div className="flex items-center gap-2 text-[12px]">
          <input
            ref={find.inputRef}
            autoFocus
            value={find.query}
            onChange={(e) => find.setQuery(e.target.value)}
            onKeyDown={onFindKey}
            placeholder="Find in diff"
            aria-label="Find in diff"
            className="h-7 min-w-0 flex-1 rounded-md border bg-card px-2 text-[12.5px] outline-none focus-visible:ring-1 focus-visible:ring-ring"
          />
          <span className="tabular shrink-0 text-muted-foreground">
            {find.query.trim() ? (find.count ? `${find.index + 1} of ${find.count}` : "No matches") : ""}
          </span>
          <Button size="icon-sm" variant="ghost" onClick={() => find.step(-1)} disabled={!find.count} aria-label="Previous match" title="Previous (⇧↵)"><ChevronUp /></Button>
          <Button size="icon-sm" variant="ghost" onClick={() => find.step(1)} disabled={!find.count} aria-label="Next match" title="Next (↵)"><ChevronDown /></Button>
          <Button size="icon-sm" variant="ghost" onClick={find.close} aria-label="Close find" title="Close (Esc)"><X /></Button>
        </div>
      )}
      {note && <p className="text-[11.5px] text-muted-foreground">{note}</p>}
      <div className="min-h-0 flex-1">
        {pending ? (
          <p className="text-[12.5px] text-muted-foreground">Computing diff…</p>
        ) : error ? (
          <p className="text-[12.5px] text-failed">{String((error as { message?: string }).message ?? error)}</p>
        ) : kind === "run" && runDiff.data?.available === false ? null : (
          <DiffViewer
            files={files}
            onLineClick={onLineClick}
            marked={marked}
            selected={selected}
            layout={settings.layout}
            collapsed={settings.collapsed}
            find={find.view}
            emptyText={kind === "commit" && commitSha === null ? "No commits on this branch since its base." : EMPTY_TEXT[kind]}
          />
        )}
      </div>
    </div>
  );
}
