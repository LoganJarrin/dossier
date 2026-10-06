import ReactMarkdown, { type Components } from "react-markdown";
import { openUrl } from "@tauri-apps/plugin-opener";
import { useStudyPlan, type TimelineRow } from "../api";
import type { PlanText } from "@/lib/bindings";
import { TimelineTable } from "../components/TimelineTable";
import { Callout } from "../components/ui";

/**
 * The plan's prose, from the personal config's `[study].plan_markdown`. Each
 * `## ` heading starts a section the pages embed by name; a line
 * `{{timeline:<list>}}` places that editable timeline table. Raw HTML in the
 * markdown is not rendered and images are never loaded.
 */

export interface PlanSection {
  heading: string;
  body: string;
}

const HEADING = /^##\s+(.+?)\s*$/;
const TIMELINE = /^\s*\{\{timeline:(sat|apps|build)\}\}\s*$/;

/** The `## ` sections in order; text before the first heading is dropped. */
export function planSections(markdown: string): PlanSection[] {
  return markdown.split("\n").reduce<PlanSection[]>((out, line) => {
    const h = HEADING.exec(line);
    if (h) return [...out, { heading: h[1], body: "" }];
    if (out.length === 0) return out;
    const last = out[out.length - 1];
    return [...out.slice(0, -1), { ...last, body: `${last.body}${line}\n` }];
  }, []);
}

export function findSection(markdown: string, heading: string): PlanSection | undefined {
  const key = heading.trim().toLowerCase();
  return planSections(markdown).find((s) => s.heading.trim().toLowerCase() === key);
}

const ROMAN = ["I", "II", "III", "IV", "V", "VI", "VII", "VIII", "IX", "X", "XI", "XII", "XIII", "XIV", "XV"];
const numeral = (i: number) => ROMAN[i] ?? String(i + 1);

export type OutlineItem =
  | { kind: "section"; key: string; title: string; body: string }
  | { kind: "tracker"; key: "tracker"; title: string; body: "" };

/**
 * The Plan page's numbered sections after "I. The week": the plan's `##`
 * sections (titled by `section_titles` when set) and the Tracker section,
 * placed after `tracker_after` or last.
 */
export function planOutline(plan: PlanText): OutlineItem[] {
  const titles = new Map(plan.pages.plan.sectionTitles.map(([h, t]) => [h.trim().toLowerCase(), t]));
  const after = plan.pages.plan.trackerAfter?.trim().toLowerCase();
  const sections = planSections(plan.markdown).map((s) => {
    const key = s.heading.trim().toLowerCase();
    return { kind: "section" as const, key, title: titles.get(key) ?? s.heading, body: s.body };
  });
  const at = after === undefined ? -1 : sections.findIndex((s) => s.key === after);
  const tracker = { kind: "tracker" as const, key: "tracker" as const, title: "Tracker", body: "" as const };
  const items: OutlineItem[] =
    at < 0 ? [...sections, tracker] : [...sections.slice(0, at + 1), tracker, ...sections.slice(at + 1)];
  return items.map((item, i) => ({ ...item, title: `${numeral(i + 1)}. ${item.title}` }));
}

/** "II. SAT" for the plan section named `heading`, or `heading` itself. */
export function usePlanTitle(heading: string): string {
  const { data } = useStudyPlan();
  const key = heading.trim().toLowerCase();
  return (data && planOutline(data).find((i) => i.key === key)?.title) ?? heading;
}

/** Whether any line of the plan places the `list` timeline. */
export function placesTimeline(markdown: string, list: string): boolean {
  return markdown.split("\n").some((line) => TIMELINE.exec(line)?.[1] === list);
}

type Chunk = { kind: "text"; text: string } | { kind: "timeline"; list: string };

function chunks(body: string): Chunk[] {
  return body.split("\n").reduce<Chunk[]>((out, line) => {
    const t = TIMELINE.exec(line);
    if (t) return [...out, { kind: "timeline", list: t[1] }];
    const last = out[out.length - 1];
    if (last?.kind === "text") return [...out.slice(0, -1), { kind: "text", text: `${last.text}${line}\n` }];
    return [...out, { kind: "text", text: `${line}\n` }];
  }, []);
}

const components: Components = {
  p: ({ children }) => <p className="my-2 text-[13px] leading-relaxed">{children}</p>,
  ul: ({ children }) => <ul className="my-2 list-disc space-y-1 pl-5 text-[13px] leading-relaxed">{children}</ul>,
  ol: ({ children }) => <ol className="my-2 list-decimal space-y-1 pl-5 text-[13px] leading-relaxed">{children}</ol>,
  strong: ({ children }) => <b className="font-medium">{children}</b>,
  // A quote is a callout; its line breaks are kept, as in a two-line callout.
  blockquote: ({ children }) => (
    <Callout>
      <div className="[&_p]:my-0 [&_p]:whitespace-pre-line">{children}</div>
    </Callout>
  ),
  h1: ({ children }) => <p className="my-2 text-[13px] font-medium">{children}</p>,
  h2: ({ children }) => <p className="my-2 text-[13px] font-medium">{children}</p>,
  h3: ({ children }) => <p className="my-2 text-[13px] font-medium">{children}</p>,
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
  img: ({ alt }) => <span className="text-muted-foreground">{alt ?? ""}</span>,
};

/** One section's body: markdown with its timeline tables in place. */
export function PlanBody({ body, timeline }: { body: string; timeline: TimelineRow[] }) {
  return (
    <>
      {chunks(body).map((c, i) =>
        c.kind === "timeline" ? (
          <div key={i} className="mt-10">
            <TimelineTable rows={timeline.filter((r) => r.list === c.list)} list={c.list} />
          </div>
        ) : (
          <ReactMarkdown key={i} components={components}>
            {c.text}
          </ReactMarkdown>
        ),
      )}
    </>
  );
}

/** The plan section named `heading` (any case), or nothing when the plan has none. */
export function PlanSectionView({ heading, timeline = [] }: { heading: string; timeline?: TimelineRow[] }) {
  const { data } = useStudyPlan();
  const section = data ? findSection(data.markdown, heading) : undefined;
  if (!section) return null;
  return <PlanBody body={section.body} timeline={timeline} />;
}
