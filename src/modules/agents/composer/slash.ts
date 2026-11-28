/**
 * The composer's `/` commands: parsing what was typed and filtering the
 * menu. Pure and import-free, so `node --test` can run it.
 */

/** Dossier's own commands, always first in the menu. */
export const BUILTIN_COMMANDS: SlashEntry[] = [
  { name: "clear", description: "Start a new Claude session for the next run", kind: "builtin" },
  { name: "compact", description: "Ask Claude Code to compact the conversation so far", kind: "builtin" },
  { name: "side", description: "Ask a side question in a read-only chat that sees this thread's conversation", kind: "builtin" },
  { name: "btw", description: "Same as /side: a quick read-only question on the side", kind: "builtin" },
];

/** The commands that open a side chat instead of messaging the thread. */
export const SIDE_COMMANDS: readonly string[] = ["side", "btw"];

export type SlashKind = "builtin" | "command" | "skill";

export interface SlashEntry {
  /** Without the leading slash, e.g. "review" or "frontend:lint". */
  name: string;
  description: string;
  kind: SlashKind;
}

/** A leading `/name` and what follows it; null when the text doesn't start with a command. */
export function parseCommand(text: string): { name: string; rest: string } | null {
  const m = /^\/([A-Za-z0-9][\w:.-]*)(?:\s+([\s\S]*))?$/.exec(text.trim());
  return m ? { name: m[1].toLowerCase(), rest: (m[2] ?? "").trim() } : null;
}

/**
 * The question of a `/side` or `/btw` message ("" when nothing follows the
 * command); null for anything else, which goes to the thread as usual.
 */
export function sideQuestion(text: string): string | null {
  const cmd = parseCommand(text);
  return cmd && SIDE_COMMANDS.includes(cmd.name) ? cmd.rest : null;
}

/** What follows the `/` while the menu should be open: the text is just `/word` so far. */
export function slashQueryOf(text: string): string | null {
  const m = /^\/([^\s/]*)$/.exec(text);
  return m ? m[1] : null;
}

/** Entries shown at most. */
export const MENU_LIMIT = 12;

/**
 * Entries matching `query`, best first: names starting with it, then names
 * containing it, then descriptions containing it; ties keep their order.
 * Case-insensitive; an empty query lists everything. Duplicate names keep the first.
 */
export function filterSlash(entries: readonly SlashEntry[], query: string, limit = MENU_LIMIT): SlashEntry[] {
  const q = query.trim().toLowerCase();
  const seen = new Set<string>();
  const ranked: { e: SlashEntry; rank: number; i: number }[] = [];
  entries.forEach((e, i) => {
    const name = e.name.toLowerCase();
    if (seen.has(name)) return;
    seen.add(name);
    const rank = !q || name.startsWith(q) ? 0 : name.includes(q) ? 1 : e.description.toLowerCase().includes(q) ? 2 : -1;
    if (rank >= 0) ranked.push({ e, rank, i });
  });
  ranked.sort((a, b) => a.rank - b.rank || a.i - b.i);
  return ranked.slice(0, limit).map((r) => r.e);
}

/** The composer text after choosing `entry`: the command and a space, ready for arguments. */
export const insertCommand = (entry: SlashEntry) => `/${entry.name} `;
