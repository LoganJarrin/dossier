import type { ReactNode } from "react";
import ReactMarkdown, { type Components } from "react-markdown";
import { useStudyPlan } from "../api";
import { Callout, Hint, Props, Tag } from "../components/ui";
import type { PageRowView, PageView, PagesView } from "@/lib/bindings";

/**
 * The study pages' own texts from the personal config (`[study.pages.*]`):
 * subtitles, property rows, callouts and hints. A page falls back to generic
 * wording for anything its config leaves out.
 */

type PageName = Exclude<keyof PagesView, "plan">;

const EMPTY_PAGE: PageView = { description: null, rows: [], callout: null, hint: null, empty: null, groups: [] };

/** The page's texts, or empty ones until the config arrives. */
export function usePageText(name: PageName): PageView {
  return useStudyPlan().data?.pages[name] ?? EMPTY_PAGE;
}

const inline: Components = {
  p: ({ children }) => <>{children}</>,
  strong: ({ children }) => <b className="font-medium">{children}</b>,
  img: ({ alt }) => <span>{alt ?? ""}</span>,
};

/** One paragraph of config text, with **bold** and `*em*` (no raw HTML). */
export function InlineText({ text }: { text: string }) {
  return <ReactMarkdown components={inline}>{text}</ReactMarkdown>;
}

function tone(t: string | null): "accent" | "outline" | undefined {
  return t === "accent" || t === "outline" ? t : undefined;
}

function rowValue(r: PageRowView): ReactNode {
  if (r.tags.length === 0) return r.text;
  return (
    <>
      {r.tags.map((t) => (
        <Tag key={t} tone={tone(r.tone ?? null)}>
          {t}
        </Tag>
      ))}
      {r.text !== "" && <span className="text-muted-foreground">{r.text}</span>}
    </>
  );
}

export function pageRows(rows: PageRowView[]): { label: string; value: ReactNode }[] {
  return rows.map((r) => ({ label: r.label, value: rowValue(r) }));
}

/** The config's property rows, when there are any. */
export function PageRows({ rows }: { rows: PageRowView[] }) {
  return rows.length > 0 ? <Props rows={pageRows(rows)} /> : null;
}

/** `text` (or `fallback`) as a callout; nothing when both are absent. */
export function PageCallout({ text, fallback }: { text: string | null; fallback?: string }) {
  const t = text ?? fallback;
  return t ? (
    <Callout>
      <InlineText text={t} />
    </Callout>
  ) : null;
}

export function PageHint({ text, fallback }: { text: string | null; fallback?: ReactNode }) {
  if (text !== null) {
    return (
      <Hint>
        <InlineText text={text} />
      </Hint>
    );
  }
  return fallback ? <Hint>{fallback}</Hint> : null;
}
