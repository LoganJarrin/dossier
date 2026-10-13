import { useState, type ReactNode } from "react";
import { ChevronRight, Folder, GitPullRequest, GraduationCap, Inbox, Newspaper, Receipt, Star, Tag, Users, Wrench, type LucideIcon } from "lucide-react";
import { cn } from "@/lib/utils";
import type { MailFolder } from "./api";

export type Selection = { folder: string; group: string | null };

const ICONS: Record<string, LucideIcon> = {
  important: Star,
  github: GitPullRequest,
  dev: Wrench,
  school: GraduationCap,
  receipts: Receipt,
  newsletters: Newspaper,
  social: Users,
  promotions: Tag,
  other: Inbox,
};

/** Folders whose sub-groups are code names (repositories) set in mono. */
const MONO_GROUPS = new Set(["github"]);

const INDENT = ["", "pl-6", "pl-10"] as const;

function RailButton({
  label,
  count,
  icon: Icon,
  active,
  level = 0,
  mono,
  onClick,
  trailing,
}: {
  label: string;
  count: number;
  icon?: LucideIcon;
  active: boolean;
  level?: 0 | 1 | 2;
  mono?: boolean;
  onClick: () => void;
  trailing?: ReactNode;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      aria-current={active ? "page" : undefined}
      className={cn(
        "flex h-7 w-full items-center gap-2 rounded-md px-2 text-left text-[12.5px] text-muted-foreground hover:bg-accent hover:text-foreground",
        INDENT[level],
        level > 0 && "text-[12px]",
        active && "bg-accent text-foreground",
      )}
    >
      {Icon && <Icon className="size-3.5 shrink-0" />}
      <span className={cn("min-w-0 flex-1 truncate", mono && "font-mono text-[11.5px]")}>{label}</span>
      {trailing}
      {count > 0 && <span className="shrink-0 text-[11.5px] tabular text-faint">{count}</span>}
    </button>
  );
}

function Chevron({ open, label, onToggle }: { open: boolean; label: string; onToggle: () => void }) {
  return (
    <ChevronRight
      role="button"
      aria-label={open ? `Collapse ${label}` : `Expand ${label}`}
      onClick={(e) => {
        e.stopPropagation();
        onToggle();
      }}
      className={cn("size-3.5 shrink-0 text-faint transition-transform", open && "rotate-90")}
    />
  );
}

/**
 * Folders with unread counts. Dev & services expands to GitHub (which
 * expands to its repositories) and to each service.
 */
export function FolderRail({
  folders,
  selection,
  onSelect,
}: {
  folders: MailFolder[];
  selection: Selection;
  onSelect: (s: Selection) => void;
}) {
  const [closed, setClosed] = useState<Set<string>>(() => new Set());
  const [showHidden, setShowHidden] = useState(false);
  const top = folders.filter((f) => !f.parent);
  const shown = top.filter((f) => !f.hidden);
  const hidden = top.filter((f) => f.hidden);
  const childrenOf = (id: string) => folders.filter((f) => f.parent === id);
  const toggle = (id: string) =>
    setClosed((s) => {
      const next = new Set(s);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });

  const renderFolder = (f: MailFolder, level: 0 | 1): ReactNode => {
    const children = childrenOf(f.id);
    const expandable = children.length > 0 || f.groups.length > 0;
    const open = expandable && !closed.has(f.id);
    return (
      <li key={f.id}>
        <RailButton
          label={f.name}
          count={f.unread}
          icon={ICONS[f.id] ?? Folder}
          active={selection.folder === f.id && selection.group === null}
          level={level}
          onClick={() => {
            onSelect({ folder: f.id, group: null });
            if (expandable && closed.has(f.id)) toggle(f.id);
          }}
          trailing={expandable && <Chevron open={open} label={f.name} onToggle={() => toggle(f.id)} />}
        />
        {open && (
          <ul className="mt-0.5 space-y-0.5">
            {children.map((c) => renderFolder(c, 1))}
            {f.groups.map((g) => (
              <li key={g.name}>
                <RailButton
                  label={g.name}
                  count={g.unread}
                  level={level === 0 ? 1 : 2}
                  mono={MONO_GROUPS.has(f.id)}
                  active={selection.folder === f.id && selection.group === g.name}
                  onClick={() => onSelect({ folder: f.id, group: g.name })}
                />
              </li>
            ))}
          </ul>
        )}
      </li>
    );
  };

  return (
    <nav aria-label="Mail folders" className="space-y-4 p-3">
      <div>
        <h2 className="micro-label mb-1.5 px-2">Folders</h2>
        <ul className="space-y-0.5">{shown.map((f) => renderFolder(f, 0))}</ul>
      </div>
      {hidden.length > 0 && (
        <div>
          <button
            type="button"
            onClick={() => setShowHidden((s) => !s)}
            className="micro-label flex w-full items-center gap-1.5 px-2 hover:text-foreground"
          >
            <ChevronRight className={cn("size-3 transition-transform", showHidden && "rotate-90")} />
            Hidden
            <span className="tabular text-faint">{hidden.reduce((n, f) => n + f.unread, 0)}</span>
          </button>
          {showHidden && <ul className="mt-1.5 space-y-0.5">{hidden.map((f) => renderFolder(f, 0))}</ul>}
        </div>
      )}
    </nav>
  );
}
