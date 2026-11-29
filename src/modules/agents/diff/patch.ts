/**
 * Unified patches turned into rows, side-by-side pairing, find in diff and
 * which files start open. Pure and import-free, so `node --test` can run it.
 */

export interface DiffLine {
  kind: "hunk" | "add" | "del" | "ctx" | "meta";
  oldNo: number | null;
  newNo: number | null;
  text: string;
}

/** The fields of a FileDiff this module reads. */
export interface PatchFile {
  path: string;
  oldPath?: string | null;
  patch: string;
}

/** Turn a unified patch into numbered rows. */
export function parsePatch(patch: string): DiffLine[] {
  const out: DiffLine[] = [];
  let oldNo = 0;
  let newNo = 0;
  let inHunk = false;
  for (const raw of patch.split("\n")) {
    const m = /^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@/.exec(raw);
    if (m) {
      oldNo = Number(m[1]);
      newNo = Number(m[2]);
      inHunk = true;
      out.push({ kind: "hunk", oldNo: null, newNo: null, text: raw });
      continue;
    }
    if (!inHunk) continue;
    if (raw.startsWith("+")) out.push({ kind: "add", oldNo: null, newNo: newNo++, text: raw.slice(1) });
    else if (raw.startsWith("-")) out.push({ kind: "del", oldNo: oldNo++, newNo: null, text: raw.slice(1) });
    else if (raw.startsWith("\\")) out.push({ kind: "meta", oldNo: null, newNo: null, text: raw });
    else if (raw !== "") out.push({ kind: "ctx", oldNo: oldNo++, newNo: newNo++, text: raw.slice(1) });
  }
  return out;
}

/** Parsed rows per file object; files are replaced, never changed, so this never goes stale. */
const parsed = new WeakMap<object, DiffLine[]>();

export function linesOf(file: PatchFile): DiffLine[] {
  let v = parsed.get(file);
  if (!v) {
    v = parsePatch(file.patch);
    parsed.set(file, v);
  }
  return v;
}

/**
 * One side-by-side row, as indexes into the file's rows. A hunk header or
 * note spans both sides (`full`); otherwise deletions pair with the
 * additions that follow them, and context shows on both sides.
 */
export interface SplitRow {
  full: number | null;
  left: number | null;
  right: number | null;
}

export function splitRows(lines: readonly DiffLine[]): SplitRow[] {
  const out: SplitRow[] = [];
  let i = 0;
  while (i < lines.length) {
    const l = lines[i];
    if (l.kind === "hunk" || l.kind === "meta") {
      out.push({ full: i, left: null, right: null });
      i++;
    } else if (l.kind === "ctx") {
      out.push({ full: null, left: i, right: i });
      i++;
    } else {
      const dels: number[] = [];
      const adds: number[] = [];
      while (i < lines.length && lines[i].kind === "del") dels.push(i++);
      while (i < lines.length && lines[i].kind === "add") adds.push(i++);
      for (let k = 0; k < Math.max(dels.length, adds.length); k++) {
        out.push({ full: null, left: dels[k] ?? null, right: adds[k] ?? null });
      }
    }
  }
  return out;
}

/** A find hit: the file's path (`row` null) or one of its rows. */
export interface DiffMatch {
  file: string;
  row: number | null;
}

/** Case-insensitive matches in paths and in added, deleted and context lines, in file then row order. */
export function findInDiff(files: readonly PatchFile[], query: string): DiffMatch[] {
  const q = query.trim().toLowerCase();
  if (!q) return [];
  const out: DiffMatch[] = [];
  for (const f of files) {
    if (f.path.toLowerCase().includes(q) || (f.oldPath ?? "").toLowerCase().includes(q)) out.push({ file: f.path, row: null });
    linesOf(f).forEach((l, row) => {
      if (l.kind !== "hunk" && l.kind !== "meta" && l.text.toLowerCase().includes(q)) out.push({ file: f.path, row });
    });
  }
  return out;
}

/** Rows a file shows; a patch left empty (binary, too large) counts as one. */
function weight(f: PatchFile): number {
  return Math.max(1, f.patch ? f.patch.split("\n").length : 1);
}

/**
 * Paths that start open: none when files are collapsed by default,
 * otherwise files in order until about `budget` rows are open, so a huge
 * diff does not mount every row at once (the first file always opens).
 */
export function initialOpen(files: readonly PatchFile[], collapsed: boolean, budget = 4000): Set<string> {
  const open = new Set<string>();
  if (collapsed) return open;
  let used = 0;
  for (const f of files) {
    const w = weight(f);
    if (open.size > 0 && used + w > budget) break;
    open.add(f.path);
    used += w;
  }
  return open;
}
