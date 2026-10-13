import { Fragment } from "react";
import { openExternal } from "@/lib/open";

const URL_RE = /\bhttps?:\/\/[^\s<>"')\]]+/gi;
const TRAILING = /[.,;:!?]+$/;

export type TextPart = { kind: "text"; value: string } | { kind: "link"; value: string };

/** Split plain text into text and http(s) link parts. Never parses HTML. */
export function splitLinks(text: string): TextPart[] {
  const parts: TextPart[] = [];
  let last = 0;
  for (const m of text.matchAll(URL_RE)) {
    const start = m.index ?? 0;
    const url = m[0].replace(TRAILING, "");
    if (start > last) parts.push({ kind: "text", value: text.slice(last, start) });
    parts.push({ kind: "link", value: url });
    last = start + url.length;
  }
  if (last < text.length) parts.push({ kind: "text", value: text.slice(last) });
  return parts;
}

/** Plain text with URLs turned into links that open in the browser. */
export function Linkified({ text }: { text: string }) {
  return (
    <>
      {splitLinks(text).map((p, i) =>
        p.kind === "text" ? (
          <Fragment key={i}>{p.value}</Fragment>
        ) : (
          <button
            key={i}
            type="button"
            onClick={() => openExternal(p.value)}
            className="inline text-left text-running underline decoration-running/40 underline-offset-2 [overflow-wrap:anywhere] hover:decoration-running"
          >
            {p.value}
          </button>
        ),
      )}
    </>
  );
}
