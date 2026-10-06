import { useMemo } from "react";
import { Link } from "react-router";
import { ExternalLink, Trash2 } from "lucide-react";
import { toast } from "sonner";
import { PageHeader } from "@/components/dossier/PageHeader";
import { Button } from "@/components/ui/button";
import { api, type WorktreeInfo } from "../api";
import { shortPath } from "../format";
import { useRemoveWorktree, useWorktrees } from "../hooks";
import { RepoAvatar } from "../components/StatusDot";

function Row({ w }: { w: WorktreeInfo }) {
  const remove = useRemoveWorktree();
  const onRemove = (force: boolean) => {
    if (!confirm(force ? `Force-remove ${shortPath(w.path)}? Uncommitted work is lost.` : `Remove ${shortPath(w.path)}?`)) return;
    remove.mutate({ repoId: w.repoId, path: w.path, force }, {
      onError: (e) => {
        const msg = String((e as { message?: string }).message ?? e);
        toast.error(msg, { action: { label: "Force", onClick: () => onRemove(true) } });
      },
    });
  };
  return (
    <div className="grid grid-cols-[minmax(0,1fr)_110px_70px_minmax(0,1fr)_90px] items-center gap-3 border-b border-hairline px-6 py-2 text-[12.5px]">
      <span className="truncate font-mono text-[12px]" title={w.path}>
        {w.branch ?? "(detached)"}
        {w.isMain && <span className="ml-2 rounded border px-1 text-[10px] text-muted-foreground">main checkout</span>}
      </span>
      <span className="font-mono text-[11.5px] text-muted-foreground tabular">
        {w.isMain ? "—" : <><span className="text-done">↑{w.ahead}</span> <span className="text-muted-foreground">↓{w.behind}</span></>}
      </span>
      <span className={w.dirty ? "text-needs" : "text-muted-foreground"}>{w.dirty ? "dirty" : "clean"}</span>
      <span className="truncate text-muted-foreground">
        {w.threadId ? <Link to={`/agents/${w.threadId}`} className="hover:text-foreground">{w.threadTitle}</Link> : shortPath(w.path)}
      </span>
      <span className="flex justify-end gap-1">
        <Button size="icon-xs" variant="ghost" onClick={() => api.openInEditor(w.path).catch((e) => toast.error(String(e.message ?? e)))} title="Open"><ExternalLink /></Button>
        {!w.isMain && <Button size="icon-xs" variant="ghost" onClick={() => onRemove(false)} title="Remove worktree" disabled={remove.isPending}><Trash2 /></Button>}
      </span>
    </div>
  );
}

export function WorktreesPage() {
  const wts = useWorktrees();
  const groups = useMemo(() => {
    const m = new Map<string, WorktreeInfo[]>();
    for (const w of wts.data ?? []) m.set(w.repoName, [...(m.get(w.repoName) ?? []), w]);
    return [...m.entries()];
  }, [wts.data]);
  return (
    <div className="flex h-full flex-col">
      <PageHeader title="Worktrees" description="Every checkout git knows about, per repository." />
      <div className="min-h-0 flex-1 overflow-y-auto pb-10">
        {wts.isPending && <p className="px-6 py-6 text-[12.5px] text-muted-foreground">Listing worktrees…</p>}
        {groups.map(([repo, list]) => (
          <section key={repo}>
            <h2 className="flex items-center gap-2 px-6 pt-5 pb-1.5 text-[12.5px] font-medium">
              <RepoAvatar name={repo} size={14} />{repo}
              <span className="text-muted-foreground tabular">{list.length}</span>
            </h2>
            <div className="grid grid-cols-[minmax(0,1fr)_110px_70px_minmax(0,1fr)_90px] gap-3 border-b px-6 pb-1">
              {["Branch", "Ahead · behind", "State", "Thread · path", ""].map((h) => <span key={h} className="micro-label">{h}</span>)}
            </div>
            {list.map((w) => <Row key={w.path} w={w} />)}
          </section>
        ))}
      </div>
    </div>
  );
}
