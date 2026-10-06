import ReactMarkdown, { type Components } from "react-markdown";
import remarkGfm from "remark-gfm";
import { openUrl } from "@tauri-apps/plugin-opener";
import { cn } from "@/lib/utils";

const components: Components = {
  a: ({ href, children }) => (
    <a
      href={href}
      onClick={(e) => {
        e.preventDefault();
        if (href && /^https?:\/\//i.test(href)) void openUrl(href);
      }}
      className="text-brand underline-offset-2 hover:underline"
    >
      {children}
    </a>
  ),
  code: ({ className, children }) => (
    <code className={cn("rounded bg-muted px-1 py-px font-mono text-[12px]", className)}>{children}</code>
  ),
  pre: ({ children }) => (
    <pre className="my-1.5 overflow-x-auto rounded-md border bg-muted/50 p-2 font-mono text-[12px] [&_code]:bg-transparent [&_code]:p-0">
      {children}
    </pre>
  ),
  ul: ({ children }) => <ul className="my-1 list-disc pl-5">{children}</ul>,
  ol: ({ children }) => <ol className="my-1 list-decimal pl-5">{children}</ol>,
  blockquote: ({ children }) => (
    <blockquote className="my-1 border-l-2 pl-2.5 text-muted-foreground">{children}</blockquote>
  ),
  p: ({ children }) => <p className="my-1 first:mt-0 last:mb-0">{children}</p>,
  h1: ({ children }) => <p className="my-1 font-semibold">{children}</p>,
  h2: ({ children }) => <p className="my-1 font-semibold">{children}</p>,
  h3: ({ children }) => <p className="my-1 font-medium">{children}</p>,
  table: ({ children }) => <table className="my-1.5 text-[12px] [&_td]:border [&_td]:px-1.5 [&_th]:border [&_th]:px-1.5">{children}</table>,
  img: ({ alt }) => <span className="text-muted-foreground">[image{alt ? `: ${alt}` : ""}]</span>,
};

/**
 * Lightweight markdown for comment bodies (GFM: lists, code, tables, task
 * lists). Raw HTML is not rendered, and remote images are never loaded.
 */
export function Markdown({ children, className }: { children: string; className?: string }) {
  return (
    <div className={cn("selectable text-[13px] leading-relaxed break-words", className)}>
      <ReactMarkdown remarkPlugins={[remarkGfm]} components={components}>
        {children}
      </ReactMarkdown>
    </div>
  );
}
