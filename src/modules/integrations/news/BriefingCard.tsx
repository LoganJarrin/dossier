import { useState } from "react";
import { ChevronRight } from "lucide-react";
import { cn } from "@/lib/utils";
import type { BriefingItem, ResearchSource } from "../api";
import { ResearchButton } from "./ResearchSheet";
import { SourceChips } from "./SourceChips";

/** Fields the backend adds to each source; absent on briefings written before them. */
type BriefingSource = ResearchSource;
type BriefingClaim = BriefingItem["claims_by_source"][number] & { kind?: string };

/** One briefing story: neutral summary, facts, claims by source, disagreements. */
export function BriefingCard({ item }: { item: BriefingItem }) {
  const [open, setOpen] = useState(false);
  return (
    <article className="rounded-lg border bg-card/60 p-4">
      <h3 className="text-[15px] font-medium leading-snug selectable">{item.headline}</h3>
      <p className="mt-1.5 text-[13.5px] leading-relaxed text-foreground/85 selectable">{item.summary}</p>

      {item.facts.length > 0 && (
        <div className="mt-3">
          <h4 className="micro-label mb-1">Facts</h4>
          <ul className="list-disc space-y-0.5 pl-5 text-[13px] text-foreground/85 selectable">
            {item.facts.map((f, i) => (
              <li key={i}>{f}</li>
            ))}
          </ul>
        </div>
      )}

      {item.claims_by_source.length > 0 && (
        <div className="mt-3">
          <button
            onClick={() => setOpen(!open)}
            className="micro-label flex items-center gap-1 hover:text-foreground"
            aria-expanded={open}
          >
            <ChevronRight className={cn("size-3 transition-transform", open && "rotate-90")} />
            Claims by source ({item.claims_by_source.length})
          </button>
          {open && (
            <dl className="mt-1.5 space-y-1 border-l pl-3 text-[13px] selectable">
              {(item.claims_by_source as BriefingClaim[]).map((c, i) => (
                <div key={i}>
                  <dt className="inline font-medium">{c.source}: </dt>
                  <dd className="inline text-foreground/85">
                    {c.claim}
                    {c.kind === "company_claim" && (
                      <span className="ml-1.5 rounded-sm border border-needs/40 px-1 text-[10px] uppercase tracking-wide text-needs">
                        company claim
                      </span>
                    )}
                  </dd>
                </div>
              ))}
            </dl>
          )}
        </div>
      )}

      {item.disagreements.length > 0 && (
        <div className="mt-3 rounded-md border border-needs/40 bg-needs/10 px-3 py-2">
          <h4 className="micro-label mb-0.5 text-needs">Disagreements and unverified claims</h4>
          <ul className="space-y-0.5 text-[12.5px] selectable">
            {item.disagreements.map((d, i) => (
              <li key={i}>{d}</li>
            ))}
          </ul>
        </div>
      )}

      {item.why_it_matters && (
        <p className="mt-3 text-[12.5px] text-muted-foreground selectable">
          <span className="micro-label mr-1.5">Why it matters</span>
          {item.why_it_matters}
        </p>
      )}

      <div className="mt-3 flex items-start gap-3">
        <div className="min-w-0 flex-1">
          <SourceChips sources={item.sources as BriefingSource[]} />
        </div>
        <ResearchButton
          storyRef={{ clusterId: item.cluster_id ?? null, url: item.sources[0]?.url ?? null }}
          title={item.headline}
        />
      </div>
    </article>
  );
}
