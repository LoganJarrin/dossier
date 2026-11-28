/** Quoting a reply into the composer. Pure and import-free, so `node --test` can run it. */

/** `quote` as a Markdown block quote followed by a blank line, appended to `draft` after a blank line when it has text. */
export function appendQuote(draft: string, quote: string): string {
  const q = quote.trim();
  if (!q) return draft;
  const block = `${q.split(/\r?\n/).map((l) => (l ? `> ${l}` : ">")).join("\n")}\n\n`;
  if (!draft.trim()) return block;
  const sep = draft.endsWith("\n\n") ? "" : draft.endsWith("\n") ? "\n" : "\n\n";
  return `${draft}${sep}${block}`;
}
