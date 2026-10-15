import { useEffect, useMemo, useState } from "react";
import { ChevronRight, Lock } from "lucide-react";
import { Link } from "react-router";
import { cn } from "@/lib/utils";
import type { Category, TreeNode } from "./api";
import { CATEGORY, CATEGORY_ORDER } from "./format";
import { chainTo } from "./reclaim";
import { Treemap, type Mode } from "./Treemap";
import { formatBytes } from "@/lib/format";

function Segmented({ mode, onChange }: { mode: Mode; onChange: (m: Mode) => void }) {
  const opts: { id: Mode; label: string }[] = [
    { id: "category", label: "Category" },
    { id: "cleanup", label: "Cleanup" },
  ];
  return (
    <div className="inline-flex rounded-md border bg-muted/50 p-0.5" role="radiogroup" aria-label="Colour tiles by">
      {opts.map((o) => (
        <button
          key={o.id}
          type="button"
          role="radio"
          aria-checked={mode === o.id}
          onClick={() => onChange(o.id)}
          className={cn(
            "h-6 rounded-[5px] px-2.5 text-[12px] text-muted-foreground transition-colors",
            mode === o.id && "bg-card text-foreground shadow-xs",
          )}
        >
          {o.label}
        </button>
      ))}
    </div>
  );
}

function Breadcrumb({ chain, onPick }: { chain: TreeNode[]; onPick: (depth: number) => void }) {
  return (
    <nav aria-label="Folder path" className="flex min-w-0 items-center gap-1 text-[12.5px]">
      {chain.map((n, i) => {
        const last = i === chain.length - 1;
        return (
          <span key={n.path} className="flex min-w-0 items-center gap-1">
            {i > 0 && <ChevronRight className="size-3 shrink-0 text-faint" />}
            <button
              type="button"
              disabled={last}
              onClick={() => onPick(i)}
              className={cn(
                "truncate font-mono",
                last ? "text-foreground" : "text-muted-foreground hover:text-foreground",
              )}
            >
              {i === 0 ? "~ Home" : n.name}
            </button>
          </span>
        );
      })}
    </nav>
  );
}

function Legend({ present }: { present: Set<Category> }) {
  return (
    <ul className="flex flex-wrap gap-x-4 gap-y-1 text-[11.5px] text-muted-foreground">
      {CATEGORY_ORDER.filter((c) => present.has(c)).map((c) => (
        <li key={c} className="flex items-center gap-1.5">
          <span className="size-2 rounded-[2px]" style={{ background: CATEGORY[c].color }} />
          {CATEGORY[c].label}
        </li>
      ))}
      <li className="flex items-center gap-1.5">
        <span className="size-2.5 rounded-[2px]" style={{ backgroundImage: "repeating-linear-gradient(135deg, var(--status-done) 0 2px, transparent 2px 4px)" }} />
        Reclaimable
      </li>
    </ul>
  );
}

function categoriesIn(node: TreeNode, out = new Set<Category>()): Set<Category> {
  out.add(node.category);
  for (const c of node.children ?? []) categoriesIn(c, out);
  return out;
}

/** One grey tile for the folders the scan leaves out; their size is unknown. */
function PrivateTile({ names }: { names: string[] }) {
  return (
    <div className="mx-3 mt-2 flex items-start gap-2.5 rounded-md border border-dashed bg-muted/40 px-3 py-2 text-[12px] text-muted-foreground">
      <Lock className="mt-0.5 size-3.5 shrink-0" />
      <p className="min-w-0 leading-5">
        <span className="text-foreground/80">Private folders (not scanned)</span> · {names.join(", ")} · size unknown. macOS asks
        before any app reads these, so Dossier leaves them out unless you include them in{" "}
        <Link to="/settings" className="underline underline-offset-2 hover:text-foreground">
          Settings
        </Link>
        .
      </p>
    </div>
  );
}

/** The Explorer card: breadcrumb, treemap, Category | Cleanup toggle and legend. */
export function Explorer({
  tree,
  recPaths,
  privateFolders,
}: {
  tree: TreeNode;
  recPaths: readonly string[];
  privateFolders: string[];
}) {
  const [openPath, setOpenPath] = useState(tree.path);
  const [mode, setMode] = useState<Mode>("category");
  // Re-find the open folder in each new tree (after a rescan or cleanup).
  const chain = useMemo(() => chainTo(tree, openPath), [tree, openPath]);
  const current = chain[chain.length - 1];
  useEffect(() => {
    if (current.path !== openPath) setOpenPath(current.path);
  }, [current.path, openPath]);
  const present = useMemo(() => categoriesIn(tree), [tree]);

  return (
    <section className="flex min-h-0 flex-col rounded-lg border bg-card/60">
      <header className="flex items-start gap-3 px-4 pt-3.5">
        <div className="min-w-0">
          <h2 className="text-[14px] font-medium">Explorer</h2>
          <p className="text-[12.5px] text-muted-foreground">Your home folder, sized by space used. Click a tile to open it.</p>
        </div>
        <div className="ml-auto shrink-0">
          <Segmented mode={mode} onChange={setMode} />
        </div>
      </header>
      <div className="mt-3 flex items-center gap-3 border-t px-4 py-2">
        <Breadcrumb chain={chain} onPick={(i) => setOpenPath(chain[i].path)} />
        <span className="ml-auto shrink-0 font-mono text-[12px] text-muted-foreground tabular">{formatBytes(current.bytes)}</span>
      </div>
      <div className="min-h-[320px] flex-1 px-3">
        <Treemap
          node={current}
          recPaths={recPaths}
          mode={mode}
          onOpen={(sub) => setOpenPath(sub[sub.length - 1].path)}
        />
      </div>
      {privateFolders.length > 0 && <PrivateTile names={privateFolders} />}
      <div className="px-4 py-3">
        <Legend present={present} />
      </div>
    </section>
  );
}
