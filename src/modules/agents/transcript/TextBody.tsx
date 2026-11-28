import { Fragment, useMemo } from "react";
import { splitMatches } from "./find";
import { splitMermaid } from "./mermaid";
import { MermaidBlock } from "./MermaidBlock";

/** `text` with each occurrence of the find query marked. */
export function Highlight({ text, query }: { text: string; query?: string }) {
  if (!query) return <>{text}</>;
  return (
    <>
      {splitMatches(text, query).map((s, i) =>
        s.hit ? <mark key={i} className="rounded-sm bg-yellow-300/70 text-inherit dark:bg-yellow-500/45">{s.text}</mark> : <Fragment key={i}>{s.text}</Fragment>,
      )}
    </>
  );
}

const PARA = "selectable text-[13.5px] leading-6 whitespace-pre-wrap";

/** Assistant text: plain as before, with closed ```mermaid fences drawn as diagrams; marked so a selection in it can be quoted. */
export function AssistantText({ text, query, onMouseUp }: { text: string; query?: string; onMouseUp?: () => void }) {
  const segments = useMemo(() => splitMermaid(text), [text]);
  if (segments.length === 1 && segments[0].type === "text") {
    return <p data-quotable onMouseUp={onMouseUp} className={PARA}><Highlight text={text} query={query} /></p>;
  }
  return (
    <div data-quotable onMouseUp={onMouseUp}>
      {segments.map((s, i) => (s.type === "text" ? <p key={i} className={PARA}><Highlight text={s.text} query={query} /></p> : <MermaidBlock key={i} code={s.code} />))}
    </div>
  );
}
