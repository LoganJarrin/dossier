// Pure parts of the Files tab: turning the backend's flat entry list
// (files/list.rs) into the rows of a collapsible tree.

export type EntryKind = "file" | "dir" | "symlink";

export interface Entry {
  path: string;
  kind: EntryKind;
}

export interface Row {
  entry: Entry;
  name: string;
  depth: number;
}

export function baseName(path: string): string {
  const i = path.lastIndexOf("/");
  return i < 0 ? path : path.slice(i + 1);
}

export function parentOf(path: string): string {
  const i = path.lastIndexOf("/");
  return i < 0 ? "" : path.slice(0, i);
}

/** Every folder above `path`, outermost first. */
export function ancestors(path: string): string[] {
  const out: string[] = [];
  for (let p = parentOf(path); p; p = parentOf(p)) out.unshift(p);
  return out;
}

const collator = new Intl.Collator(undefined, { numeric: true, sensitivity: "base" });

/** Children per folder ("" is the root): folders first, then by name. */
export function childrenIndex(entries: Entry[]): Map<string, Entry[]> {
  const index = new Map<string, Entry[]>();
  for (const e of entries) {
    const parent = parentOf(e.path);
    const list = index.get(parent);
    if (list) list.push(e);
    else index.set(parent, [e]);
  }
  for (const list of index.values()) {
    list.sort((a, b) => {
      const ad = a.kind === "dir" ? 0 : 1;
      const bd = b.kind === "dir" ? 0 : 1;
      return ad - bd || collator.compare(baseName(a.path), baseName(b.path));
    });
  }
  return index;
}

/** The rows on screen: the root's children and those of every expanded folder. */
export function visibleRows(index: Map<string, Entry[]>, expanded: ReadonlySet<string>): Row[] {
  const rows: Row[] = [];
  const walk = (parent: string, depth: number) => {
    for (const entry of index.get(parent) ?? []) {
      rows.push({ entry, name: baseName(entry.path), depth });
      if (entry.kind === "dir" && expanded.has(entry.path)) walk(entry.path, depth + 1);
    }
  };
  walk("", 0);
  return rows;
}

export function toggle(expanded: ReadonlySet<string>, path: string): Set<string> {
  const next = new Set(expanded);
  if (next.has(path)) next.delete(path);
  else next.add(path);
  return next;
}

/** Line numbers for the viewer's gutter. */
export function gutter(text: string): string {
  let lines = 1;
  for (let i = 0; i < text.length; i++) if (text.charCodeAt(i) === 10) lines++;
  if (text.endsWith("\n")) lines--;
  return Array.from({ length: Math.max(lines, 1) }, (_, i) => String(i + 1)).join("\n");
}
