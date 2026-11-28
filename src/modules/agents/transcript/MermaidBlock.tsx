import { useEffect, useState } from "react";

let chain: Promise<unknown> = Promise.resolve();
let nextId = 0;

/** Drawn diagrams by theme and code: virtual rows remount as they scroll back in, and should not redraw or change height. */
const drawn = new Map<string, string>();
const DRAWN_MAX = 60;
const isDark = () => document.documentElement.classList.contains("dark");
const cacheKey = (code: string) => `${isDark() ? "dark" : "light"}\n${code}`;

function remember(key: string, svg: string) {
  drawn.delete(key);
  drawn.set(key, svg);
  if (drawn.size > DRAWN_MAX) drawn.delete(drawn.keys().next().value as string);
}

/** Mermaid is imported the first time a diagram appears. Strict security: assistant text is untrusted, so mermaid sanitises labels and blocks scripts and clicks. */
async function renderSvg(code: string): Promise<string> {
  const { default: mermaid } = await import("mermaid");
  mermaid.initialize({ startOnLoad: false, securityLevel: "strict", theme: isDark() ? "dark" : "default" });
  const id = `dossier-mermaid-${++nextId}`;
  try {
    const { svg } = await mermaid.render(id, code);
    return svg;
  } finally {
    // A failed render can leave its scratch element in the body.
    document.getElementById(id)?.remove();
    document.getElementById(`d${id}`)?.remove();
  }
}

/** One render at a time: mermaid keeps global state between initialize and render. */
function queued(code: string): Promise<string> {
  const key = cacheKey(code);
  const p = chain.then(() => renderSvg(code)).then((svg) => {
    remember(key, svg);
    return svg;
  });
  chain = p.catch(() => undefined);
  return p;
}

/** A ```mermaid block drawn as a diagram; the code shows while it loads and stays if it cannot be drawn. */
export function MermaidBlock({ code }: { code: string }) {
  const [state, setState] = useState<{ svg: string | null; failed: boolean }>(() => ({ svg: drawn.get(cacheKey(code)) ?? null, failed: false }));
  useEffect(() => {
    const cached = drawn.get(cacheKey(code));
    if (cached) {
      setState((s) => (s.svg === cached ? s : { svg: cached, failed: false }));
      return;
    }
    let alive = true;
    queued(code).then(
      (svg) => alive && setState({ svg, failed: false }),
      () => alive && setState({ svg: null, failed: true }),
    );
    return () => {
      alive = false;
    };
  }, [code]);
  if (state.svg) {
    return <div className="my-2 overflow-x-auto rounded-md border bg-card/40 p-3 [&_svg]:mx-auto [&_svg]:h-auto [&_svg]:max-w-full" dangerouslySetInnerHTML={{ __html: state.svg }} />;
  }
  return (
    <div className="my-2">
      <pre className="selectable overflow-x-auto rounded bg-muted/60 p-2 font-mono text-[11.5px] leading-4 whitespace-pre">{code}</pre>
      {state.failed && <p className="mt-0.5 text-[11px] text-muted-foreground">This diagram could not be drawn, so its code is shown.</p>}
    </div>
  );
}
