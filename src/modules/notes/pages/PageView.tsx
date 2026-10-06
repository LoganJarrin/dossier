import { lazy, Suspense, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Link, useNavigate, useParams } from "react-router";
import { useQueryClient } from "@tanstack/react-query";
import { Download, MessageSquare, MoreHorizontal, Star, Trash2 } from "lucide-react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import { errorMessage, isAppError } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { notesApi, rememberBase, savePage, usePage, useTree, useTreeMutations, type Page, type PagePatch } from "../api";
import { CommentCountBadge, CommentsPanel } from "../comments/CommentsPanel";

import { IconPicker } from "../components/IconPicker";
import type { EditorHandle, SaveStatus } from "../editor/NoteEditor";
import { appendedSince, mergeAppended } from "../merge";
import { breadcrumbs, displayTitle, indexTree, isContainer } from "../tree";
import { Backlinks } from "./Backlinks";
import { TrashBanner } from "./TrashBanner";
import { timeAgo } from "@/lib/format";

const NoteEditor = lazy(() => import("../editor/NoteEditor"));
const TITLE_SAVE_MS = 600;

export function PageView() {
  const { pageId = "" } = useParams();
  const { data: page, error, isLoading } = usePage(pageId);
  if (isLoading) return <div className="p-10 text-[13px] text-muted-foreground">Loading…</div>;
  if (error || !page) {
    return (
      <div className="p-10 text-[13px] text-muted-foreground">
        {error ? errorMessage(error) : "This page does not exist."}{" "}
        <Link to="/notes" className="text-brand hover:underline">Back to notes</Link>
      </div>
    );
  }
  return <PageBody key={page.id} page={page} />;
}

function useTitleAutosave(page: Page, save: (title: string) => Promise<unknown>) {
  const [title, setTitle] = useState(page.title);
  const timer = useRef<number | null>(null);
  const latest = useRef({ title, saved: page.title });
  latest.current.title = title;
  const flush = useCallback(() => {
    if (timer.current !== null) window.clearTimeout(timer.current);
    timer.current = null;
    const { title: t, saved } = latest.current;
    if (t !== saved) {
      latest.current.saved = t;
      // A failed save leaves the title unsaved, so the next flush tries again.
      save(t).catch(() => {
        if (latest.current.saved === t) latest.current.saved = saved;
      });
    }
  }, [save]);
  const change = (t: string) => {
    setTitle(t);
    if (timer.current !== null) window.clearTimeout(timer.current);
    timer.current = window.setTimeout(flush, TITLE_SAVE_MS);
  };
  useEffect(() => flush, [flush]);
  return { title, change, flush };
}

function PageBody({ page }: { page: Page }) {
  const navigate = useNavigate();
  const tree = useTree();
  const index = useMemo(() => indexTree(tree.data), [tree.data]);
  const meta = index.byId.get(page.id) ?? page;
  const crumbs = breadcrumbs(index, page.id).slice(0, -1);
  const m = useTreeMutations();
  const [showComments, setShowComments] = useState(false);
  const editorRef = useRef<EditorHandle | null>(null);
  const onReady = useCallback((h: EditorHandle | null) => void (editorRef.current = h), []);
  const trashed = !!page.deletedAt && !index.byId.has(page.id);

  const qc = useQueryClient();
  const fail = (e: unknown) => toast.error(errorMessage(e));
  const save = useCallback(
    (patch: PagePatch) => {
      const p = savePage(qc, page.id, patch);
      p.catch((e: unknown) => toast.error(errorMessage(e)));
      return p;
    },
    [qc, page.id],
  );
  const saveTitle = useCallback((title: string) => save({ title }), [save]);
  const { title, change, flush } = useTitleAutosave(page, saveTitle);
  const [saveStatus, setSaveStatus] = useState<SaveStatus>("saved");
  // The document as last saved from here; a different one in the cache came
  // from outside (quick capture added a line).
  const ownContent = useRef(page.contentJson);
  // The server document the open edit started from, for merging on a conflict.
  const baseContent = useRef(page.contentJson);
  const [editorKey, setEditorKey] = useState(0);
  useEffect(() => rememberBase(page.id, page.updatedAt), [page.id]); // eslint-disable-line react-hooks/exhaustive-deps
  const onSaveContent = useCallback(
    async (contentJson: string) => {
      ownContent.current = contentJson;
      try {
        // The editor retries and shows the failure itself; no toast per retry.
        const meta = await savePage(qc, page.id, { contentJson });
        baseContent.current = contentJson;
        return meta;
      } catch (e) {
        if (!isAppError(e) || e.code !== "conflict") throw e;
        // Another module appended to the page: keep this edit, add what it appended, save again.
        const latest = await notesApi.get(page.id);
        const added = appendedSince(baseContent.current, contentJson, latest.contentJson);
        const merged = mergeAppended(baseContent.current, contentJson, latest.contentJson);
        rememberBase(page.id, latest.updatedAt);
        ownContent.current = merged;
        const meta = await savePage(qc, page.id, { contentJson: merged });
        baseContent.current = merged;
        if (added.length > 0) {
          // Into the open editor, so typing during this round trip is kept; the next autosave carries both.
          if (editorRef.current) editorRef.current.append(added);
          else setEditorKey((k) => k + 1);
        }
        return meta;
      }
    },
    [qc, page.id],
  );
  useEffect(() => {
    if (page.contentJson === ownContent.current) return;
    // An open edit saves over it; that save merges the outside change in.
    if (editorRef.current?.isDirty()) return;
    ownContent.current = page.contentJson;
    baseContent.current = page.contentJson;
    rememberBase(page.id, page.updatedAt);
    setEditorKey((k) => k + 1);
  }, [page.contentJson]);

  const exportMd = async () => {
    editorRef.current?.flush();
    const body = editorRef.current?.toMarkdown() ?? "";
    const name = displayTitle({ title });
    try {
      const path = await notesApi.exportMarkdown(name, `# ${name}\n\n${body}`);
      if (path) toast.success("Exported as Markdown.");
    } catch (e) {
      fail(e);
    }
  };

  const trash = () =>
    m.remove.mutate(page.id, {
      onSuccess: () => {
        toast(`Moved “${displayTitle({ title })}” to the trash.`, {
          action: { label: "Undo", onClick: () => m.restore.mutate(page.id) },
        });
        navigate("/notes");
      },
      onError: fail,
    });

  return (
    <div className="flex h-full min-w-0 flex-1">
      <div className="flex min-w-0 flex-1 flex-col">
        <header className="flex h-11 shrink-0 items-center gap-1 border-b px-4 text-[12.5px]">
          <nav className="flex min-w-0 items-center gap-1 text-muted-foreground">
            {crumbs.map((c) => (
              <span key={c.id} className="flex min-w-0 items-center gap-1">
                <Link to={`/notes/${c.id}`} className="truncate rounded px-1 hover:bg-muted hover:text-foreground">
                  {c.icon ? `${c.icon} ` : ""}
                  {displayTitle(c)}
                </Link>
                <span className="text-faint">/</span>
              </span>
            ))}
            <span className="truncate px-1 text-foreground/90">{displayTitle({ title })}</span>
          </nav>
          <span className="ml-auto shrink-0 pr-2 text-[11.5px] text-muted-foreground" title={new Date(meta.updatedAt).toLocaleString()}>
            {saveStatus === "failed" ? (
              <span className="text-destructive">Couldn’t save. Trying again…</span>
            ) : saveStatus === "saving" ? (
              "Saving…"
            ) : (
              `Edited ${timeAgo(meta.updatedAt)}`
            )}
          </span>
          <Button
            variant="ghost"
            size="icon-sm"
            disabled={trashed}
            aria-label={meta.favorite ? "Remove favorite" : "Add to favorites"}
            onClick={() => save({ favorite: !meta.favorite })}
          >
            <Star className={cn(meta.favorite && "fill-needs text-needs")} />
          </Button>
          <Button variant={showComments ? "secondary" : "ghost"} size="sm" onClick={() => setShowComments((v) => !v)}>
            <MessageSquare />
            <CommentCountBadge targetKind="notes.page" targetId={page.id} />
          </Button>
          <DropdownMenu>
            <DropdownMenuTrigger asChild>
              <Button variant="ghost" size="icon-sm" aria-label="More">
                <MoreHorizontal />
              </Button>
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end" className="w-48">
              <DropdownMenuItem onSelect={() => void exportMd()}>
                <Download /> Export as Markdown
              </DropdownMenuItem>
              <DropdownMenuItem variant="destructive" disabled={trashed || isContainer(meta)} onSelect={trash}>
                <Trash2 /> Move to trash
              </DropdownMenuItem>
            </DropdownMenuContent>
          </DropdownMenu>
        </header>

        <div className="min-h-0 flex-1 overflow-y-auto">
          {trashed && <TrashBanner page={page} />}
          <div className="mx-auto w-full max-w-[860px] pt-12 pb-32">
            <div className="px-[54px]">
              <IconPicker
                icon={meta.icon}
                onChange={(icon) => save({ icon })}
                className={cn(!meta.icon && "opacity-0 hover:opacity-100 focus:opacity-100")}
              />
              <textarea
                value={title}
                readOnly={trashed}
                onChange={(e) => change(e.target.value)}
                onBlur={flush}
                onKeyDown={(e) => e.key === "Enter" && e.preventDefault()}
                placeholder="Untitled"
                rows={1}
                className="mt-2 block field-sizing-content w-full resize-none bg-transparent text-[34px] leading-tight font-semibold tracking-tight outline-none placeholder:text-faint"
              />
            </div>
            <div className="mt-4">
              <Suspense fallback={<div className="px-[54px] text-[13px] text-muted-foreground">Loading editor…</div>}>
                <NoteEditor
                  key={editorKey}
                  contentJson={page.contentJson}
                  editable={!trashed}
                  onSave={onSaveContent}
                  onReady={onReady}
                  onStatus={setSaveStatus}
                />
              </Suspense>
            </div>
            <Backlinks pageId={page.id} />
          </div>
        </div>
      </div>
      {showComments && (
        <aside className="flex w-[340px] shrink-0 flex-col border-l p-3">
          <CommentsPanel targetKind="notes.page" targetId={page.id} className="h-full" />
        </aside>
      )}
    </div>
  );
}
