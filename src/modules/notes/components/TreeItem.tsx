import { useState, type DragEvent } from "react";
import { NavLink } from "react-router";
import { ArrowDown, ArrowUp, ChevronRight, CornerLeftUp, FileText, MoreHorizontal, Plus, Star, Trash2 } from "lucide-react";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import { cn } from "@/lib/utils";
import type { PageMeta } from "../api";
import { useNotesUi } from "../store";
import { displayTitle, isContainer, isWithin, positionBeside, type TreeIndex } from "../tree";
import { useClearOnDragEnd } from "./useClearOnDragEnd";

export interface TreeActions {
  addChild: (parentId: string | null) => void;
  move: (id: string, parentId: string | null, position?: number) => void;
  toggleFavorite: (page: PageMeta) => void;
  trash: (page: PageMeta) => void;
}

interface TreeItemProps {
  page: PageMeta;
  depth: number;
  index: TreeIndex;
  actions: TreeActions;
}

const DRAG_TYPE = "application/x-dossier-page";

export function TreeItem({ page, depth, index, actions }: TreeItemProps) {
  const kids = index.children.get(page.id) ?? [];
  const open = useNotesUi((s) => s.expanded.has(page.id));
  const setExpanded = useNotesUi((s) => s.setExpanded);
  const [dropping, setDropping] = useState(false);
  useClearOnDragEnd(dropping, setDropping);
  const siblings = index.children.get(page.parentId && index.byId.has(page.parentId) ? page.parentId : "") ?? [];
  const at = siblings.findIndex((s) => s.id === page.id);

  const onDrop = (e: DragEvent) => {
    e.preventDefault();
    setDropping(false);
    const dragged = e.dataTransfer.getData(DRAG_TYPE);
    if (!dragged || isWithin(index, page.id, dragged)) return;
    actions.move(dragged, page.id);
    setExpanded(page.id, true);
  };

  const nudge = (side: "before" | "after") => {
    const neighbour = siblings[side === "before" ? at - 1 : at + 1];
    if (neighbour) actions.move(page.id, page.parentId, positionBeside(siblings, neighbour.id, side));
  };

  return (
    <li>
      <div
        draggable
        onDragStart={(e) => {
          e.dataTransfer.setData(DRAG_TYPE, page.id);
          e.dataTransfer.effectAllowed = "move";
        }}
        onDragOver={(e) => {
          if (!e.dataTransfer.types.includes(DRAG_TYPE)) return;
          e.preventDefault();
          setDropping(true);
        }}
        onDragLeave={() => setDropping(false)}
        onDrop={onDrop}
        className={cn("group/row relative rounded-md", dropping && "ring-1 ring-brand")}
        style={{ paddingLeft: depth * 12 }}
      >
        <NavLink
          to={`/notes/${page.id}`}
          className={({ isActive }) =>
            cn(
              "flex h-7 items-center gap-1.5 rounded-md pr-12 pl-1 text-[13px] text-foreground/85 hover:bg-muted",
              isActive && "bg-muted text-foreground",
            )
          }
        >
          <button
            onClick={(e) => {
              e.preventDefault();
              setExpanded(page.id, !open);
            }}
            className={cn("grid size-4 place-items-center rounded text-muted-foreground hover:bg-accent", !kids.length && "invisible")}
            aria-label={open ? "Collapse" : "Expand"}
          >
            <ChevronRight className={cn("size-3 transition-transform", open && "rotate-90")} />
          </button>
          {page.icon ? (
            <span className="w-4 text-center text-[13px] leading-none">{page.icon}</span>
          ) : (
            <FileText className="size-3.5 shrink-0 text-muted-foreground" />
          )}
          <span className="truncate">{displayTitle(page)}</span>
        </NavLink>
        <div className="absolute top-1/2 right-1 flex -translate-y-1/2 items-center opacity-0 group-hover/row:opacity-100 has-[[data-state=open]]:opacity-100">
          <DropdownMenu>
            <DropdownMenuTrigger asChild>
              <button className="grid size-5 place-items-center rounded text-muted-foreground hover:bg-accent" aria-label="Page actions">
                <MoreHorizontal className="size-3.5" />
              </button>
            </DropdownMenuTrigger>
            <DropdownMenuContent align="start" className="w-44">
              <DropdownMenuItem onSelect={() => actions.toggleFavorite(page)}>
                <Star /> {page.favorite ? "Remove favorite" : "Add to favorites"}
              </DropdownMenuItem>
              <DropdownMenuItem disabled={at <= 0} onSelect={() => nudge("before")}>
                <ArrowUp /> Move up
              </DropdownMenuItem>
              <DropdownMenuItem disabled={at < 0 || at >= siblings.length - 1} onSelect={() => nudge("after")}>
                <ArrowDown /> Move down
              </DropdownMenuItem>
              <DropdownMenuItem disabled={!page.parentId} onSelect={() => actions.move(page.id, null)}>
                <CornerLeftUp /> Move to top level
              </DropdownMenuItem>
              <DropdownMenuSeparator />
              <DropdownMenuItem variant="destructive" disabled={isContainer(page)} onSelect={() => actions.trash(page)}>
                <Trash2 /> Move to trash
              </DropdownMenuItem>
            </DropdownMenuContent>
          </DropdownMenu>
          <button
            onClick={() => {
              actions.addChild(page.id);
              setExpanded(page.id, true);
            }}
            className="grid size-5 place-items-center rounded text-muted-foreground hover:bg-accent"
            aria-label="Add a page inside"
          >
            <Plus className="size-3.5" />
          </button>
        </div>
      </div>
      {open && kids.length > 0 && (
        <ul>
          {kids.map((k) => (
            <TreeItem key={k.id} page={k} depth={depth + 1} index={index} actions={actions} />
          ))}
        </ul>
      )}
    </li>
  );
}

export { DRAG_TYPE };
