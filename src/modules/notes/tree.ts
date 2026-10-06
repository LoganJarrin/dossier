import type { PageMeta } from "./api";

export interface TreeIndex {
  byId: Map<string, PageMeta>;
  /** Children per parent id ("" = root), sorted by position. */
  children: Map<string, PageMeta[]>;
}

export function indexTree(rows: PageMeta[] | undefined): TreeIndex {
  const byId = new Map<string, PageMeta>();
  const children = new Map<string, PageMeta[]>();
  for (const r of rows ?? []) byId.set(r.id, r);
  for (const r of rows ?? []) {
    // Orphans (parent missing from the live set) render at the root.
    const key = r.parentId && byId.has(r.parentId) ? r.parentId : "";
    children.set(key, [...(children.get(key) ?? []), r]);
  }
  for (const [k, list] of children) {
    children.set(
      k,
      [...list].sort((a, b) => a.position - b.position || a.createdAt.localeCompare(b.createdAt)),
    );
  }
  return { byId, children };
}

/** Root-first chain of ancestors including the page itself. */
export function breadcrumbs(index: TreeIndex, id: string): PageMeta[] {
  const out: PageMeta[] = [];
  const seen = new Set<string>();
  let cur = index.byId.get(id);
  while (cur && !seen.has(cur.id)) {
    seen.add(cur.id);
    out.unshift(cur);
    cur = cur.parentId ? index.byId.get(cur.parentId) : undefined;
  }
  return out;
}

/** True when `candidate` is `id` or one of its descendants. */
export function isWithin(index: TreeIndex, candidate: string, id: string): boolean {
  return breadcrumbs(index, candidate).some((p) => p.id === id);
}

/**
 * Position that places a page just before/after `sibling` among `siblings`
 * (fractional indexing on the REAL `position` column).
 */
export function positionBeside(
  siblings: PageMeta[],
  siblingId: string,
  side: "before" | "after",
): number {
  const i = siblings.findIndex((s) => s.id === siblingId);
  if (i < 0) return (siblings.at(-1)?.position ?? 0) + 1;
  const here = siblings[i].position;
  const neighbour = side === "before" ? siblings[i - 1] : siblings[i + 1];
  if (!neighbour) return side === "before" ? here - 1 : here + 1;
  return (here + neighbour.position) / 2;
}

export function displayTitle(p: { title: string } | undefined | null): string {
  return p?.title.trim() || "Untitled";
}

/** Journal / Linked notes folders created by Dossier itself. */
export function isContainer(p: PageMeta): boolean {
  return !!p.linkedKind?.startsWith("notes.") && p.linkedId === "root";
}

export function recentPages(rows: PageMeta[] | undefined, n: number): PageMeta[] {
  return [...(rows ?? [])]
    .filter((r) => !isContainer(r))
    .sort((a, b) => b.updatedAt.localeCompare(a.updatedAt))
    .slice(0, n);
}

