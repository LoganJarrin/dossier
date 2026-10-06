import { useMutation, useQuery, useQueryClient, type QueryClient } from "@tanstack/react-query";
import { today } from "@/lib/ipc";
import { coalescingQueue } from "@/lib/coalescingQueue";
import { commands } from "@/lib/bindings";
import type { PageMeta_Serialize, Page_Serialize, PagePatch_Deserialize, SearchHit_Serialize, PageRef_Serialize } from "@/lib/bindings";
export type PageMeta = PageMeta_Serialize;
export type Page = Page_Serialize;
export type PagePatch = PagePatch_Deserialize;
export type SearchHit = SearchHit_Serialize;
export type PageRef = PageRef_Serialize;

export const notesKeys = {
  all: ["notes"] as const,
  tree: ["notes", "tree"] as const,
  trash: ["notes", "trash"] as const,
  page: (id: string) => ["notes", "page", id] as const,
  backlinks: (id: string) => ["notes", "backlinks", id] as const,
  search: (q: string) => ["notes", "search", q] as const,
};

export const notesApi = {
  tree: () => commands.notesTree(),
  trash: () => commands.notesTrashList(),
  get: (id: string) => commands.notesGet(id),
  create: (args: { parentId?: string | null; title?: string; icon?: string }) =>
    commands.notesCreate(args.parentId ?? null, args.title ?? null, args.icon ?? null),
  update: (id: string, patch: PagePatch) => commands.notesUpdate(id, patch),
  move: (id: string, parentId: string | null, position?: number) =>
    commands.notesMove(id, parentId, position ?? null),
  remove: (id: string) => commands.notesDelete(id),
  restore: (id: string) => commands.notesRestore(id, null),
  purge: (id: string) => commands.notesPurge(id),
  emptyTrash: () => commands.notesEmptyTrash(),
  search: (query: string, limit = 30) => commands.notesSearch(query, limit),
  backlinks: (id: string) => commands.notesBacklinks(id),
  daily: (day = today()) => commands.notesDaily(day),
  exportMarkdown: (fileName: string, markdown: string) =>
    commands.notesExportMarkdown(fileName, markdown),
};

/** Replace one row of the cached tree without refetching (used by autosave). */
export function patchTreeCache(qc: QueryClient, meta: PageMeta) {
  qc.setQueryData<PageMeta[]>(notesKeys.tree, (rows) =>
    rows?.map((r) => (r.id === meta.id ? { ...r, ...meta } : r)),
  );
}

export function useTree() {
  return useQuery({ queryKey: notesKeys.tree, queryFn: notesApi.tree });
}

export function useTrash() {
  return useQuery({ queryKey: notesKeys.trash, queryFn: notesApi.trash });
}

export function usePage(id: string | undefined) {
  return useQuery({
    queryKey: notesKeys.page(id ?? ""),
    queryFn: () => notesApi.get(id!),
    enabled: !!id,
    // The editor owns the live document; never refetch it underneath the user.
    staleTime: Infinity,
    refetchOnWindowFocus: false,
  });
}

export function useBacklinks(id: string) {
  return useQuery({ queryKey: notesKeys.backlinks(id), queryFn: () => notesApi.backlinks(id) });
}

export function useSearch(q: string) {
  const query = q.trim();
  return useQuery({
    queryKey: notesKeys.search(query),
    queryFn: () => notesApi.search(query),
    enabled: query.length > 0,
    placeholderData: (prev) => prev,
  });
}

/** Mutations that change the tree shape; each refreshes tree + trash. */
export function useTreeMutations() {
  const qc = useQueryClient();
  const refresh = () => {
    void qc.invalidateQueries({ queryKey: notesKeys.tree });
    void qc.invalidateQueries({ queryKey: notesKeys.trash });
  };
  return {
    create: useMutation({ mutationFn: notesApi.create, onSuccess: refresh }),
    move: useMutation({
      mutationFn: (a: { id: string; parentId: string | null; position?: number }) =>
        notesApi.move(a.id, a.parentId, a.position),
      onSuccess: refresh,
    }),
    remove: useMutation({ mutationFn: notesApi.remove, onSuccess: refresh }),
    restore: useMutation({
      mutationFn: notesApi.restore,
      onSuccess: (meta) => {
        refresh();
        void qc.invalidateQueries({ queryKey: notesKeys.page(meta.id) });
      },
    }),
    purge: useMutation({ mutationFn: notesApi.purge, onSuccess: refresh }),
    emptyTrash: useMutation({ mutationFn: notesApi.emptyTrash, onSuccess: refresh }),
    update: useMutation({
      mutationFn: (a: { id: string; patch: PagePatch }) => notesApi.update(a.id, a.patch),
      onSuccess: (meta) => patchTreeCache(qc, meta),
    }),
  };
}

/** Each page's `updatedAt` as last loaded or saved here: what content saves are checked against. */
const bases = new Map<string, string>();

export function rememberBase(id: string, updatedAt: string) {
  bases.set(id, updatedAt);
}

// Autosaves for one page commit in order; queued ones merge so only the latest content is written.
const queueUpdate = coalescingQueue((id: string, patch: PagePatch) => {
  const sent = patch.contentJson === undefined ? patch : { ...patch, baseUpdatedAt: bases.get(id) };
  return notesApi.update(id, sent).then((meta) => {
    bases.set(id, meta.updatedAt);
    return { meta, patch };
  });
});

/**
 * Save a patch and fold the result into the tree and page caches. A plain
 * function (not a hook) so saves flushed during unmount still land in cache.
 */
export async function savePage(qc: QueryClient, id: string, edit: PagePatch): Promise<PageMeta> {
  // `patch` is what was actually written, which may include later edits merged in.
  const { meta, patch } = await queueUpdate(id, edit);
  patchTreeCache(qc, meta);
  qc.setQueryData<Page>(notesKeys.page(id), (old) =>
    old ? { ...old, ...meta, contentJson: patch.contentJson ?? old.contentJson } : old,
  );
  if (patch.title !== undefined) void qc.invalidateQueries({ queryKey: ["notes", "backlinks"] });
  return meta;
}

/** Open (creating if needed) today's journal page; resolves to its id. */
export async function openDaily(qc: QueryClient): Promise<string> {
  const page = await notesApi.daily();
  qc.setQueryData(notesKeys.page(page.id), page);
  void qc.invalidateQueries({ queryKey: notesKeys.tree });
  return page.id;
}
