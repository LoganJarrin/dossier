import { useMemo, useState } from "react";
import { RefreshCw, Sparkles } from "lucide-react";
import { PageHeader } from "@/components/dossier/PageHeader";
import { Button } from "@/components/ui/button";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { today } from "@/lib/ipc";
import { useBriefing, useGenerateBriefing, useNewsSources, useNewsStories, useRefreshNews, type NewsStory, type SourceKindTag } from "../api";
import { openExternal } from "@/lib/open";

import { BriefingCard } from "./BriefingCard";
import { ResearchButton } from "./ResearchSheet";
import { timeAgo } from "@/lib/format";

const ALL = "__all";
const STORY_HOURS = 36;

/** Coarse kind of a source's publisher, as the ranking counts it. */
type KindGroup = "official" | "news" | "research" | "community";
const KIND_GROUPS: { value: KindGroup; label: string }[] = [
  { value: "official", label: "Official sources" },
  { value: "news", label: "Press" },
  { value: "research", label: "Research" },
  { value: "community", label: "Commentary and community" },
];

function kindGroup(k: SourceKindTag): KindGroup | null {
  if (k === "official_lab" || k === "official_platform") return "official";
  if (k === "research_venue") return "research";
  if (k === "news") return "news";
  if (k === "community") return "community";
  return null;
}

/** Distinct publishers and kinds behind a story; aggregator pages are discussion, not publishers. */
function diversity(story: NewsStory) {
  const content = story.sources.filter((s) => s.sourceKind !== "aggregator");
  const outlets = [...new Set(content.map((s) => s.org || s.name))];
  const kinds = [...new Set(content.map((s) => kindGroup(s.sourceKind)).filter((k): k is KindGroup => k !== null))];
  return { outlets, kinds };
}

const KIND_LABEL: Record<KindGroup, string> = { official: "official", news: "press", research: "research", community: "community" };

function StoryRow({ story }: { story: NewsStory }) {
  const { outlets, kinds } = diversity(story);
  const names = outlets.length > 0 ? outlets : [...new Set(story.sources.map((s) => s.name))];
  return (
    <li className="flex items-start gap-2 border-t pr-3 first:border-t-0 hover:bg-accent/60">
      <button onClick={() => openExternal(story.url)} className="flex min-w-0 flex-1 items-start gap-3 py-2 pl-3 text-left">
        <span
          className="mt-0.5 w-7 shrink-0 text-right font-mono text-[11.5px] text-muted-foreground tabular"
          title="Distinct outlets covering this story"
        >
          {Math.max(outlets.length, 1)}
        </span>
        <span className="min-w-0 flex-1">
          <span className="block text-[13px]">{story.title}</span>
          <span className="block truncate text-[11.5px] text-muted-foreground">
            {kinds.map((k) => (
              <span key={k} className="mr-1.5 rounded-sm border px-1 text-[10px] uppercase tracking-wide text-faint">
                {KIND_LABEL[k]}
              </span>
            ))}
            {names.join(" · ")}
            {story.points ? ` · ${story.points} points` : ""} · {timeAgo(story.published)}
          </span>
        </span>
      </button>
      <div className="pt-2">
        <ResearchButton storyRef={{ clusterId: story.clusterId }} title={story.title} />
      </div>
    </li>
  );
}

export function NewsPage() {
  const day = today();
  const briefing = useBriefing(day);
  const stories = useNewsStories(STORY_HOURS);
  const sources = useNewsSources().data ?? [];
  const refresh = useRefreshNews();
  const generate = useGenerateBriefing();
  const [source, setSource] = useState(ALL);
  const [kind, setKind] = useState<string>(ALL);

  const filtered = useMemo(
    () =>
      (stories.data ?? []).filter(
        (s) =>
          (source === ALL || s.sources.some((x) => x.sourceId === source)) &&
          (kind === ALL || s.sources.some((x) => kindGroup(x.sourceKind) === kind)),
      ),
    [stories.data, source, kind],
  );
  const stored = briefing.data;

  return (
    <div className="flex h-full flex-col">
      <PageHeader
        title="AI news"
        description="A neutral briefing with every claim attributed"
        actions={
          <>
            <Button size="sm" variant="outline" disabled={refresh.isPending} onClick={() => refresh.mutate(undefined)}>
              <RefreshCw className={refresh.isPending ? "animate-spin" : undefined} /> Refresh
            </Button>
            <Button size="sm" disabled={generate.isPending} onClick={() => generate.mutate(day)}>
              <Sparkles /> {generate.isPending ? "Writing…" : "Generate briefing"}
            </Button>
          </>
        }
      />
      <div className="mx-auto w-full max-w-[820px] space-y-8 px-6 py-6">
        <section>
          <div className="mb-3 flex items-baseline gap-2">
            <h2 className="micro-label">Briefing</h2>
            {stored && (
              <span className="text-[12px] text-muted-foreground">
                {stored.day === day ? "today" : stored.day} · written {timeAgo(stored.data.generatedAt)}
              </span>
            )}
          </div>
          {stored && stored.data.items.length > 0 ? (
            <div className="space-y-3">
              {stored.data.items.map((it, i) => (
                <BriefingCard key={`${it.story ?? i}:${it.headline}`} item={it} />
              ))}
            </div>
          ) : (
            <p className="text-[13px] text-muted-foreground">
              The briefing is written every morning at 7:00 AM from the stories covered by the most independent outlets
              and kinds of source. Choose “Generate briefing” to write one now.
            </p>
          )}
        </section>

        <section>
          <div className="mb-2 flex items-center gap-2">
            <h2 className="micro-label">All stories</h2>
            <span className="text-[12px] text-faint tabular">{filtered.length}</span>
            <Select value={kind} onValueChange={setKind}>
              <SelectTrigger size="sm" className="ml-auto w-52">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={ALL}>All kinds of source</SelectItem>
                {KIND_GROUPS.map((k) => (
                  <SelectItem key={k.value} value={k.value}>
                    {k.label}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
            <Select value={source} onValueChange={setSource}>
              <SelectTrigger size="sm" className="w-56">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={ALL}>All sources</SelectItem>
                {sources
                  .filter((s) => s.enabled)
                  .map((s) => (
                    <SelectItem key={s.id} value={s.id}>
                      {s.name}
                    </SelectItem>
                  ))}
              </SelectContent>
            </Select>
          </div>
          <p className="mb-2 text-[12px] text-faint">
            Stories are ranked by how many independent outlets, and how many kinds of source, covered them in the last{" "}
            {STORY_HOURS} hours. The number on the left counts those outlets; aggregator points count only a little.
          </p>
          <ul className="overflow-hidden rounded-lg border">
            {filtered.map((s) => (
              <StoryRow key={s.clusterId} story={s} />
            ))}
            {filtered.length === 0 && (
              <li className="px-3 py-6 text-center text-[12.5px] text-muted-foreground">
                {stories.isLoading ? "Loading…" : "No stories yet. Choose Refresh to fetch the feeds."}
              </li>
            )}
          </ul>
        </section>
      </div>
    </div>
  );
}
