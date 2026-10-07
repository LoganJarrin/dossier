import { useEffect } from "react";
import { keepPreviousData, useQuery, useQueryClient } from "@tanstack/react-query";
import type { BackendEvent } from "@/lib/ipc";
import { commands, events } from "@/lib/bindings";
import { mutationTouchesBrief, updateTouchesBrief } from "./briefTriggers";
import type { SectionStatus, TrainingBrief, AgentsBrief, FocusLine } from "@/lib/bindings";
export type { SectionStatus, TrainingBrief, AgentsBrief, FocusLine };
import type { BriefEvent_Serialize, CalendarBrief_Serialize, StudyBrief_Serialize, MailBrief_Serialize, NewsBrief_Serialize, Brief_Serialize, SearchItem_Serialize, SearchGroup_Serialize, SearchResults_Serialize } from "@/lib/bindings";
export type BriefEvent = BriefEvent_Serialize;
export type CalendarBrief = CalendarBrief_Serialize;
export type StudyBrief = StudyBrief_Serialize;
export type MailBrief = MailBrief_Serialize;
export type NewsBrief = NewsBrief_Serialize;
export type Brief = Brief_Serialize;
export type SearchItem = SearchItem_Serialize;
export type SearchGroup = SearchGroup_Serialize;
export type SearchResults = SearchResults_Serialize;
export type Section<T> = { status: SectionStatus; hint: string | null; data: T | null };

export type SectionId = "calendar" | "study" | "training" | "agents" | "mail" | "news";

/** Settings → Daily brief (core settings key `home.brief`). */
export type BriefSettingsValue = { sections: { id: SectionId; enabled: boolean }[]; focus: boolean };

export const SECTION_LABELS: Record<SectionId, string> = {
  calendar: "Calendar",
  study: "Study",
  training: "Training",
  agents: "Agents",
  mail: "Mail digest",
  news: "AI news",
};
export const DEFAULT_BRIEF_SETTINGS: BriefSettingsValue = {
  sections: (Object.keys(SECTION_LABELS) as SectionId[]).map((id) => ({ id, enabled: true })),
  focus: false,
};

/** Fill in sections the stored value does not mention, as the backend does. */
export function normaliseSettings(v: Partial<BriefSettingsValue> | null | undefined): BriefSettingsValue {
  const known = Object.keys(SECTION_LABELS) as SectionId[];
  const seen = new Set<SectionId>();
  const sections: BriefSettingsValue["sections"] = [];
  for (const s of v?.sections ?? []) {
    if (known.includes(s.id) && !seen.has(s.id)) {
      seen.add(s.id);
      sections.push({ id: s.id, enabled: s.enabled !== false });
    }
  }
  for (const id of known) if (!seen.has(id)) sections.push({ id, enabled: true });
  return { sections, focus: v?.focus === true };
}

// ---- queries ----

export const homeKeys = {
  all: ["home"] as const,
  brief: (day: string) => ["home", "brief", day] as const,
  focus: (day: string) => ["home", "focus", day] as const,
  search: (q: string) => ["home", "search", q] as const,
};

const FIVE_MIN = 5 * 60_000;

export const useBrief = (day: string) =>
  useQuery({
    queryKey: homeKeys.brief(day),
    queryFn: () => commands.homeBrief(day),
    refetchInterval: FIVE_MIN,
    placeholderData: keepPreviousData,
  });

/** The focus line; fetched only when enabled, never blocks the brief. */
export const useFocus = (day: string, enabled: boolean) =>
  useQuery({
    queryKey: homeKeys.focus(day),
    queryFn: () => commands.homeFocus(day, null),
    enabled,
    staleTime: Infinity,
    retry: false,
  });

export const regenerateFocus = (day: string) => commands.homeFocus(day, true);

export const useHomeSearch = (query: string) =>
  useQuery({
    queryKey: homeKeys.search(query),
    queryFn: () => commands.homeSearch(query, 5),
    enabled: query.trim().length > 0,
    staleTime: 10_000,
    placeholderData: keepPreviousData,
  });

/** Agents events that change what the brief shows (integrations updates are filtered by kind). */
const AGENT_EVENTS: BackendEvent<unknown>[] = [events.agentsThreadUpdated, events.agentsNeedsYou];
/** Coalesce bursts (a run finishing emits several events) into one refetch. */
const LIVE_DEBOUNCE_MS = 600;

/**
 * Keep the brief fresh: refetch on agents events, on integrations updates
 * that touch its sections, and after Study, Training and brief-setting
 * writes (they have no backend event; see `mutationTouchesBrief`).
 */
export function useBriefLive() {
  const qc = useQueryClient();
  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | undefined;
    const refresh = () => {
      clearTimeout(timer);
      timer = setTimeout(() => qc.invalidateQueries({ queryKey: ["home", "brief"] }), LIVE_DEBOUNCE_MS);
    };
    let cancelled = false;
    const unlisteners: (() => void)[] = [];
    const keep = (p: Promise<() => void>) =>
      p.then((fn) => (cancelled ? fn() : unlisteners.push(fn))).catch(() => {});
    for (const ev of AGENT_EVENTS) keep(ev.listen(refresh));
    keep(
      events.integrationsUpdated.listen((e) => {
        if (updateTouchesBrief(e.payload.kind)) refresh();
      }),
    );
    const unsubscribe = qc.getMutationCache().subscribe((e) => {
      if (e.type === "updated" && e.action.type === "success" && mutationTouchesBrief(e.mutation.options.mutationKey)) refresh();
    });
    return () => {
      cancelled = true;
      clearTimeout(timer);
      unsubscribe();
      unlisteners.forEach((fn) => fn());
    };
  }, [qc]);
}
