import { useMemo, useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { useVirtualizer } from "@tanstack/react-virtual";
import { ChevronDown, ChevronRight, ExternalLink, File, Folder, Link2, RefreshCw } from "lucide-react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { commands } from "@/lib/bindings";
import { errorMessage } from "@/lib/ipc";
import { formatBytes } from "@/lib/format";
import { cn } from "@/lib/utils";
import { api, type Thread } from "../api";
import { childrenIndex, gutter, toggle, visibleRows, type Entry } from "./logic";

// Commands live in src-tauri/src/modules/agents/files/commands.rs.
const filesApi = {
  list: (threadId: string) => commands.agentsFilesList(threadId),
  read: (threadId: string, path: string) => commands.agentsFilesRead(threadId, path),
};
type FileView = Awaited<ReturnType<typeof filesApi.read>>;

const ROW = 24;

function Tree({ entries, selected, onSelect }: { entries: Entry[]; selected: string | null; onSelect: (path: string) => void }) {
  const [expanded, setExpanded] = useState<Set<string>>(() => new Set());
  const index = useMemo(() => childrenIndex(entries), [entries]);
  const rows = useMemo(() => visibleRows(index, expanded), [index, expanded]);
  const scroller = useRef<HTMLDivElement>(null);
  const v = useVirtualizer({ count: rows.length, getScrollElement: () => scroller.current, estimateSize: () => ROW, overscan: 12 });
  return (
    <div ref={scroller} className="h-full overflow-auto py-1">
      <div style={{ height: v.getTotalSize(), position: "relative" }}>
        {v.getVirtualItems().map((vi) => {
          const r = rows[vi.index];
          const dir = r.entry.kind === "dir";
          const open = dir && expanded.has(r.entry.path);
          const Icon = dir ? Folder : r.entry.kind === "symlink" ? Link2 : File;
          return (
            <button
              key={r.entry.path}
              style={{ position: "absolute", top: 0, left: 0, right: 0, height: ROW, transform: `translateY(${vi.start}px)`, paddingLeft: 8 + r.depth * 14 }}
              className={cn(
                "flex items-center gap-1.5 pr-2 text-left text-[12px] hover:bg-accent/50",
                selected === r.entry.path && "bg-accent text-foreground",
              )}
              title={r.entry.kind === "symlink" ? `${r.entry.path} (symlink; opens only if it stays inside the worktree)` : r.entry.path}
              onClick={() => (dir ? setExpanded((s) => toggle(s, r.entry.path)) : onSelect(r.entry.path))}
            >
              {dir ? (open ? <ChevronDown className="size-3 shrink-0" /> : <ChevronRight className="size-3 shrink-0" />) : <span className="w-3 shrink-0" />}
              <Icon className="size-3.5 shrink-0 text-muted-foreground" />
              <span className="truncate">{r.name}</span>
            </button>
          );
        })}
      </div>
    </div>
  );
}

function Body({ file }: { file: FileView }) {
  const b = file.body;
  if (b.kind === "image") {
    // Through <img> only: an SVG shown this way cannot run scripts.
    return (
      <div className="p-4">
        <img src={`data:${b.mime};base64,${b.data}`} alt={file.path} className="max-w-full rounded border bg-[repeating-conic-gradient(#8881_0%_25%,transparent_0%_50%)] bg-[length:16px_16px]" />
      </div>
    );
  }
  if (b.kind === "binary") return <p className="p-4 text-[12.5px] text-muted-foreground">Binary file ({formatBytes(file.size)}), not shown.</p>;
  if (b.kind === "too_large") return <p className="p-4 text-[12.5px] text-muted-foreground">This image is {formatBytes(file.size)}, too large to preview here.</p>;
  return (
    <div>
      {b.truncated && (
        <p className="sticky top-0 z-10 border-b bg-needs/10 px-4 py-1.5 text-[12px] text-needs">
          Showing the first 1 MB of {formatBytes(file.size)}. Open it in your editor to see the rest.
        </p>
      )}
      <div className="flex font-mono text-[12px] leading-[1.5]">
        <pre className="shrink-0 border-r px-3 py-2 text-right text-faint select-none">{gutter(b.text)}</pre>
        <pre className="selectable min-w-0 flex-1 px-3 py-2 whitespace-pre">{b.text}</pre>
      </div>
    </div>
  );
}

function Viewer({ thread, path }: { thread: Thread; path: string }) {
  const q = useQuery({ queryKey: ["agents", "file", thread.id, path], queryFn: () => filesApi.read(thread.id, path), staleTime: 0, gcTime: 30_000 });
  const openInEditor = () => api.openInEditor(`${thread.worktreePath}/${path}`).catch((e) => toast.error(errorMessage(e)));
  return (
    <div className="flex h-full min-w-0 flex-col">
      <div className="flex items-center gap-2 border-b px-4 py-1.5 text-[12px]">
        <span className="selectable min-w-0 truncate font-mono">{path}</span>
        {q.data && <span className="shrink-0 text-faint tabular">{formatBytes(q.data.size)}</span>}
        <span className="shrink-0 text-faint">read-only</span>
        <Button size="sm" variant="ghost" className="ml-auto h-6 px-2 text-[11px]" onClick={() => void openInEditor()}>
          <ExternalLink />Open in editor
        </Button>
      </div>
      <div className="min-h-0 flex-1 overflow-auto">
        {q.isPending && <p className="p-4 text-[12.5px] text-muted-foreground">Loading…</p>}
        {q.isError && <p className="p-4 text-[12.5px] text-failed">{errorMessage(q.error)}</p>}
        {q.data && <Body file={q.data} />}
      </div>
    </div>
  );
}

/** The Files tab: the worktree's tree (what git tracks or would track) and a read-only viewer. */
export function FilesView({ thread }: { thread: Thread }) {
  const [selected, setSelected] = useState<string | null>(null);
  const tree = useQuery({ queryKey: ["agents", "files", thread.id], queryFn: () => filesApi.list(thread.id), staleTime: 10_000 });
  const entries = tree.data?.entries ?? [];
  return (
    <div className="flex min-h-0 flex-1">
      <div className="flex w-[280px] shrink-0 flex-col border-r">
        <div className="flex items-center gap-2 border-b px-3 py-1.5 text-[11.5px] text-muted-foreground">
          <span className="tabular">{tree.data ? `${entries.length.toLocaleString()} items` : "Files"}</span>
          <button className="ml-auto rounded p-1 hover:bg-accent/50" onClick={() => void tree.refetch()} aria-label="Refresh" title="Refresh">
            <RefreshCw className={cn("size-3", tree.isFetching && "animate-spin")} />
          </button>
        </div>
        {tree.data?.truncated && <p className="border-b px-3 py-1.5 text-[11.5px] text-needs">Only the first 20,000 items are listed.</p>}
        <div className="min-h-0 flex-1">
          {tree.isPending && <p className="p-3 text-[12px] text-muted-foreground">Loading…</p>}
          {tree.isError && <p className="p-3 text-[12px] text-failed">{errorMessage(tree.error)}</p>}
          {tree.data && <Tree entries={entries} selected={selected} onSelect={setSelected} />}
        </div>
      </div>
      <div className="min-w-0 flex-1">
        {selected ? <Viewer key={selected} thread={thread} path={selected} /> : <p className="p-6 text-[12.5px] text-muted-foreground">Pick a file to view it.</p>}
      </div>
    </div>
  );
}
