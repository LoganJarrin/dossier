import { useEffect, useMemo, useState } from "react";
import { NavLink, useNavigate, useParams } from "react-router";
import { useQueryClient } from "@tanstack/react-query";
import { CalendarDays, FileText, MessageSquare, Plus, Search, Trash2 } from "lucide-react";
import { toast } from "sonner";
import { errorMessage } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { openDaily, useTree, useTreeMutations, type PageMeta } from "../api";
import { useCommentsInbox } from "../comments/api";
import { useNotesUi } from "../store";
import { breadcrumbs, displayTitle, indexTree } from "../tree";
import { DRAG_TYPE, TreeItem, type TreeActions } from "./TreeItem";
import { useClearOnDragEnd } from "./useClearOnDragEnd";

const rowClass = ({ isActive }: { isActive: boolean }) =>
  cn(
    "flex h-7 w-full items-center gap-2 rounded-md px-2 text-[13px] text-foreground/80 hover:bg-muted",
    isActive && "bg-muted text-foreground",
  );

/** Left column of the Notes area: quick actions, favorites, the page tree. */
export function PageTree() {
  const { data, isLoading } = useTree();
  const index = useMemo(() => indexTree(data), [data]);
  const { pageId } = useParams();
  const navigate = useNavigate();
  const qc = useQueryClient();
  const m = useTreeMutations();
  const setSearchOpen = useNotesUi((s) => s.setSearchOpen);
  const expandMany = useNotesUi((s) => s.expandMany);
  const inbox = useCommentsInbox();
  const [rootDrop, setRootDrop] = useState(false);
  useClearOnDragEnd(rootDrop, setRootDrop);

  // Reveal the open page in the tree.
  useEffect(() => {
    if (!pageId) return;
    const chain = breadcrumbs(index, pageId).slice(0, -1).map((p) => p.id);
    if (chain.length) expandMany(chain);
  }, [pageId, index, expandMany]);

  const fail = (e: unknown) => toast.error(errorMessage(e));
  const actions: TreeActions = {
    addChild: (parentId) =>
      m.create.mutate({ parentId }, { onSuccess: (p) => navigate(`/notes/${p.id}`), onError: fail }),
    move: (id, parentId, position) => m.move.mutate({ id, parentId, position }, { onError: fail }),
    toggleFavorite: (page: PageMeta) =>
      m.update.mutate({ id: page.id, patch: { favorite: !page.favorite } }, { onError: fail }),
    trash: (page: PageMeta) =>
      m.remove.mutate(page.id, {
        onSuccess: () => {
          toast(`Moved “${displayTitle(page)}” to the trash.`, {
            action: { label: "Undo", onClick: () => m.restore.mutate(page.id) },
          });
          if (pageId && breadcrumbs(index, pageId).some((p) => p.id === page.id)) navigate("/notes");
        },
        onError: fail,
      }),
  };

  const today = () =>
    openDaily(qc)
      .then((id) => navigate(`/notes/${id}`))
      .catch(fail);

  const favorites = (data ?? []).filter((p) => p.favorite);
  const roots = index.children.get("") ?? [];

  return (
    <aside className="flex w-[248px] shrink-0 flex-col border-r bg-sidebar/40">
      <div className="space-y-0.5 p-2 pt-3">
        <button className={rowClass({ isActive: false })} onClick={() => setSearchOpen(true)}>
          <Search className="size-3.5 opacity-70" /> Search
        </button>
        <button className={rowClass({ isActive: false })} onClick={() => void today()}>
          <CalendarDays className="size-3.5 opacity-70" /> Today
        </button>
        <NavLink to="/notes/comments" className={rowClass}>
          <MessageSquare className="size-3.5 opacity-70" /> Comments
          {!!inbox.data?.length && (
            <span className="ml-auto text-[11px] text-muted-foreground tabular">{inbox.data.length}</span>
          )}
        </NavLink>
        <button className={rowClass({ isActive: false })} onClick={() => actions.addChild(null)}>
          <Plus className="size-3.5 opacity-70" /> New page
        </button>
      </div>

      <div className="min-h-0 flex-1 overflow-y-auto px-2 pb-3">
        {favorites.length > 0 && (
          <>
            <p className="micro-label px-2 pt-3 pb-1">Favorites</p>
            <ul>
              {favorites.map((p) => (
                <li key={p.id}>
                  <NavLink to={`/notes/${p.id}`} className={rowClass}>
                    {p.icon ? <span className="w-4 text-center">{p.icon}</span> : <FileText className="size-3.5 opacity-70" />}
                    <span className="truncate">{displayTitle(p)}</span>
                  </NavLink>
                </li>
              ))}
            </ul>
          </>
        )}
        <p
          className={cn("micro-label rounded px-2 pt-3 pb-1", rootDrop && "text-brand")}
          onDragOver={(e) => {
            if (!e.dataTransfer.types.includes(DRAG_TYPE)) return;
            e.preventDefault();
            setRootDrop(true);
          }}
          onDragLeave={() => setRootDrop(false)}
          onDrop={(e) => {
            e.preventDefault();
            setRootDrop(false);
            const id = e.dataTransfer.getData(DRAG_TYPE);
            if (id) actions.move(id, null);
          }}
        >
          Pages
        </p>
        {isLoading ? (
          <p className="px-2 py-1 text-[12.5px] text-muted-foreground">Loading…</p>
        ) : roots.length === 0 ? (
          <p className="px-2 py-1 text-[12.5px] text-muted-foreground">No pages yet.</p>
        ) : (
          <ul>
            {roots.map((p) => (
              <TreeItem key={p.id} page={p} depth={0} index={index} actions={actions} />
            ))}
          </ul>
        )}
      </div>

      <div className="border-t p-2">
        <NavLink to="/notes/trash" className={rowClass}>
          <Trash2 className="size-3.5 opacity-70" /> Trash
        </NavLink>
      </div>
    </aside>
  );
}
