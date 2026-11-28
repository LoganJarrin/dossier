/**
 * Assistant text cut into plain text and closed ```mermaid fences. Other
 * text is left as it is; a fence still streaming (no closing line yet)
 * stays text until it closes. Pure and import-free, so `node --test` can
 * run it.
 */

export type Segment = { type: "text"; text: string } | { type: "mermaid"; code: string };

const OPEN = /^[ \t]*```mermaid[ \t]*$/;
const CLOSE = /^[ \t]*```[ \t]*$/;

export function splitMermaid(text: string): Segment[] {
  if (!text.includes("```mermaid")) return [{ type: "text", text }];
  const lines = text.split("\n");
  const out: Segment[] = [];
  let buf: string[] = [];
  const flush = () => {
    const t = buf.join("\n");
    if (t.trim()) out.push({ type: "text", text: t });
    buf = [];
  };
  let i = 0;
  while (i < lines.length) {
    if (OPEN.test(lines[i])) {
      let j = i + 1;
      while (j < lines.length && !CLOSE.test(lines[j])) j++;
      if (j < lines.length) {
        flush();
        out.push({ type: "mermaid", code: lines.slice(i + 1, j).join("\n") });
        i = j + 1;
        continue;
      }
    }
    buf.push(lines[i]);
    i++;
  }
  flush();
  return out;
}
