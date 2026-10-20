import { useEffect, useState } from "react";
import { Globe, RefreshCw, Telescope } from "lucide-react";
import { errorMessage } from "@/lib/ipc";
import { Button } from "@/components/ui/button";
import { Sheet, SheetContent, SheetDescription, SheetHeader, SheetTitle } from "@/components/ui/sheet";
import { useResearch, useRunResearch, type Research, type ResearchRef } from "../api";
import { openExternal } from "@/lib/open";

import { SourceChips } from "./SourceChips";
import { timeAgo } from "@/lib/format";

function List({ title, items, tone }: { title: string; items: string[]; tone?: "caution" }) {
  if (items.length === 0) return null;
  return (
    <section
      className={tone === "caution" ? "rounded-md border border-needs/40 bg-needs/10 px-3 py-2" : undefined}
    >
      <h4 className={tone === "caution" ? "micro-label mb-1 text-needs" : "micro-label mb-1"}>{title}</h4>
      <ul className="list-disc space-y-1 pl-5 text-[13px] leading-relaxed text-foreground/85 selectable">
        {items.map((t, i) => (
          <li key={i}>{t}</li>
        ))}
      </ul>
    </section>
  );
}

function Prose({ title, text }: { title: string; text: string }) {
  if (!text) return null;
  return (
    <section>
      <h4 className="micro-label mb-1">{title}</h4>
      <p className="text-[13.5px] leading-relaxed text-foreground/90 selectable">{text}</p>
    </section>
  );
}

function ResearchBody({ r }: { r: Research }) {
  const read = [
    `${r.inputs.articles} ${r.inputs.articles === 1 ? "article" : "articles"} read in full`,
    r.inputs.comments > 0 ? `${r.inputs.comments} Hacker News comments` : null,
    r.inputs.web ? "web search allowed" : "no web search",
  ].filter(Boolean);
  return (
    <div className="space-y-4">
      <p className="text-[12px] text-faint">
        Written {timeAgo(r.generatedAt)} · {read.join(" · ")}
      </p>
      <Prose title="Background" text={r.background} />
      <Prose title="What's new" text={r.whatsNew} />
      <List title="Key details" items={r.keyDetails} />
      {r.claimsBySource.length > 0 && (
        <section>
          <h4 className="micro-label mb-1">What each source claims</h4>
          <dl className="space-y-1 border-l pl-3 text-[13px] selectable">
            {r.claimsBySource.map((c, i) => (
              <div key={i}>
                <dt className="inline font-medium">{c.source}: </dt>
                <dd className="inline text-foreground/85">
                  {c.claim}
                  {c.kind === "company_claim" && (
                    <span className="ml-1.5 rounded-sm border border-needs/40 px-1 text-[10px] uppercase tracking-wide text-needs">
                      company claim, unconfirmed
                    </span>
                  )}
                </dd>
              </div>
            ))}
          </dl>
        </section>
      )}
      <List title="Skeptical takes and caveats" items={r.skepticalTakes} tone="caution" />
      <List title="From the discussion (community opinion)" items={r.communityViews} />
      <List title="Open questions" items={r.openQuestions} />
      <List title="What to watch next" items={r.watchNext} />
      <section>
        <h4 className="micro-label mb-1.5">Sources</h4>
        <SourceChips sources={r.sources} />
      </section>
      {r.webSources.length > 0 && (
        <section>
          <h4 className="micro-label mb-1.5">Found by web search (not checked by Dossier)</h4>
          <ul className="space-y-1 text-[12.5px]">
            {r.webSources.map((s) => (
              <li key={s.url}>
                <button
                  onClick={() => openExternal(s.url)}
                  className="inline-flex max-w-full items-center gap-1.5 text-left text-muted-foreground hover:text-foreground"
                  title={s.url}
                >
                  <Globe className="size-3 shrink-0" />
                  <span className="truncate">{s.name}</span>
                </button>
              </li>
            ))}
          </ul>
        </section>
      )}
    </div>
  );
}

/** Whole seconds since `since` (ms) while `running`, ticking every second. */
function useElapsed(running: boolean, since: number) {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (!running) return;
    const t = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(t);
  }, [running]);
  return running ? Math.max(0, Math.round((now - since) / 1000)) : 0;
}

function Progress({ secs }: { secs: number }) {
  const step =
    secs < 15
      ? "Reading every source in full and the Hacker News discussion…"
      : "Writing the research. This usually takes one to three minutes, a little longer when it searches the web.";
  const clock = `${Math.floor(secs / 60)}:${String(secs % 60).padStart(2, "0")}`;
  return (
    <div className="space-y-3 py-6">
      <div className="h-1 overflow-hidden rounded-full bg-muted">
        <div className="h-full w-1/3 animate-pulse rounded-full bg-primary/60" />
      </div>
      <p className="text-[13px] text-muted-foreground">{step}</p>
      <p className="text-[12px] text-faint tabular">{clock} elapsed</p>
    </div>
  );
}

/** "Research" button that opens a side sheet with a deeper look at one story. */
export function ResearchButton({ storyRef, title }: { storyRef: ResearchRef; title: string }) {
  const [open, setOpen] = useState(false);
  const cached = useResearch(storyRef, open);
  const run = useRunResearch(storyRef);
  const secs = useElapsed(run.isPending, run.submittedAt);
  const research = cached.data;
  const canResearch = Boolean(storyRef.clusterId || storyRef.url);

  // First open with nothing cached: start right away.
  useEffect(() => {
    if (open && cached.isSuccess && cached.data === null && run.isIdle) run.mutate();
  }, [open, cached.isSuccess, cached.data, run]);

  return (
    <>
      <Button size="xs" variant="outline" disabled={!canResearch} onClick={() => setOpen(true)}>
        <Telescope /> Research
      </Button>
      <Sheet open={open} onOpenChange={setOpen}>
        <SheetContent side="right" style={{ width: "min(640px, 100vw)", maxWidth: "none" }}>
          <SheetHeader className="border-b pr-12">
            <SheetTitle className="leading-snug">{research?.headline ?? title}</SheetTitle>
            <SheetDescription>
              A deeper, attributed look at this story. Company claims stay labelled until someone independent confirms
              them.
            </SheetDescription>
            {research && !run.isPending && (
              <div className="pt-2">
                <Button size="xs" variant="outline" onClick={() => run.mutate()}>
                  <RefreshCw /> Refresh
                </Button>
              </div>
            )}
          </SheetHeader>
          <div className="min-h-0 flex-1 overflow-y-auto px-4 pb-6">
            {run.isPending ? (
              <Progress secs={secs} />
            ) : run.isError ? (
              <div className="space-y-3 py-6">
                <p className="text-[13px] text-destructive selectable">{errorMessage(run.error)}</p>
                <Button size="sm" variant="outline" onClick={() => run.mutate()}>
                  <RefreshCw /> Try again
                </Button>
              </div>
            ) : cached.isError ? (
              <p className="py-6 text-[13px] text-destructive">{errorMessage(cached.error)}</p>
            ) : research ? (
              <ResearchBody r={research} />
            ) : (
              <p className="py-6 text-[13px] text-muted-foreground">Loading…</p>
            )}
          </div>
        </SheetContent>
      </Sheet>
    </>
  );
}
