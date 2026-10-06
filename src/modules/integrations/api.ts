import { useEffect } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import { errorMessage, type PayloadOf } from "@/lib/ipc";
import { useBackendEvent } from "@/lib/hooks";
import { isSignInCancelled } from "./settings/connectLink";
import { keysForUpdate } from "./lib/updateKeys";
import { moduleAction } from "@/lib/query";
import { commands, events } from "@/lib/bindings";
import type { FeedKind } from "@/lib/bindings";
export type { FeedKind };
import type { GoogleAccount_Serialize, IcsCalendar_Serialize, CalendarInfo_Serialize, DigestLine_Serialize, DigestSection_Serialize, MailDigest_Serialize, SourceRef_Serialize, BriefingItem_Serialize, Briefing_Serialize, NewsSource_Serialize, StorySource_Serialize, NewsStory_Serialize, Research_Serialize, JobStatus_Serialize } from "@/lib/bindings";
export type GoogleAccount = GoogleAccount_Serialize;
export type IcsCalendar = IcsCalendar_Serialize;
export type CalendarInfo = CalendarInfo_Serialize;
export type DigestLine = DigestLine_Serialize;
export type DigestSection = DigestSection_Serialize;
export type MailDigest = MailDigest_Serialize;
export type SourceRef = SourceRef_Serialize;
export type BriefingItem = BriefingItem_Serialize;
export type Briefing = Briefing_Serialize;
export type NewsSource = NewsSource_Serialize;
export type StorySource = StorySource_Serialize;
export type NewsStory = NewsStory_Serialize;
export type Research = Research_Serialize;
export type JobStatus = JobStatus_Serialize;

/** The `account` value of calendars subscribed by iCal address. */
export const ICS_ACCOUNT = "ics";

export type CalendarEvent = {
  source: "google" | "calcom" | "ics";
  account: string;
  calendarId: string;
  eventId: string;
  title: string;
  startAt: string;
  endAt: string;
  allDay: boolean;
  startDay: string | null;
  endDay: string | null;
  location: string | null;
  /** Not sent by the backend yet; the popover shows it when a source provides it. */
  description?: string | null;
  meetLink: string | null;
  attendees: number;
  status: string;
  htmlLink: string | null;
  eventType: string | null;
  updated: string | null;
  color: string;
  calendarName: string;
  /** Other calendars that hold the same event; set when copies are merged. */
  alsoIn?: string[];
};

export type StoredDigest<T> = { day: string; data: T };

/** Registry kind of a source's link: who published it, not which feed carried it. */
export type SourceKindTag = "official_lab" | "official_platform" | "research_venue" | "news" | "aggregator" | "community";

export type ResearchSource = SourceRef;
/** Which story to research: its cluster id, or any of its source URLs for older briefings. */
export type ResearchRef = { clusterId?: string | null; url?: string | null };

// ---- query keys + live updates ----

const K = ["integrations"] as const;
export const keys = {
  all: K,
  accounts: [...K, "accounts"] as const,
  calendars: [...K, "calendars"] as const,
  ics: [...K, "ics"] as const,
  events: (from: string, to: string) => [...K, "events", from, to] as const,
  digest: (kind: "mail" | "news", day: string) => [...K, "digest", kind, day] as const,
  sources: [...K, "sources"] as const,
  stories: (hours: number) => [...K, "stories", hours] as const,
  research: (ref: ResearchRef) => [...K, "research", ref.clusterId ?? "", ref.url ?? ""] as const,
  status: [...K, "status"] as const,
};

/** Refresh only the keys the update's `kind` can change (see `keysForUpdate`). */
export function useIntegrationsLive() {
  const qc = useQueryClient();
  useBackendEvent(events.integrationsUpdated, (p) => {
    for (const queryKey of keysForUpdate(p.kind)) void qc.invalidateQueries({ queryKey });
  });
}

// ---- queries ----

export const useAccounts = () =>
  useQuery({ queryKey: keys.accounts, queryFn: () => commands.integrationsGoogleAccounts() });

export const useCalendars = () =>
  useQuery({ queryKey: keys.calendars, queryFn: () => commands.integrationsCalendars() });

export const useIcsCalendars = () =>
  useQuery({ queryKey: keys.ics, queryFn: () => commands.integrationsIcsList() });

export const useEvents = (from: string, to: string) =>
  useQuery({
    queryKey: keys.events(from, to),
    queryFn: () => commands.integrationsEvents(from, to),
    refetchInterval: 60_000,
  });

export const useMailDigest = (day: string) =>
  useQuery({ queryKey: keys.digest("mail", day), queryFn: () => commands.integrationsMailDigestGet(day) });

export const useBriefing = (day: string) =>
  useQuery({ queryKey: keys.digest("news", day), queryFn: () => commands.integrationsNewsBriefingGet(day) });

export const useNewsSources = () =>
  useQuery({ queryKey: keys.sources, queryFn: () => commands.integrationsNewsSources() });

export const useNewsStories = (hours: number) =>
  useQuery({
    queryKey: keys.stories(hours),
    queryFn: () => commands.integrationsNewsStories(hours),
  });

/** Cached research for a story (null when none yet). */
export const useResearch = (ref: ResearchRef, enabled: boolean) =>
  useQuery({
    queryKey: keys.research(ref),
    queryFn: () => commands.integrationsNewsResearchGet(ref.clusterId ?? null, ref.url ?? null),
    enabled,
  });

/** Research a story now; the result replaces the cached one. Errors are shown inline by the caller. */
export function useRunResearch(ref: ResearchRef) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: () => commands.integrationsNewsResearchRun(ref.clusterId ?? null, ref.url ?? null),
    onSuccess: (r) => qc.setQueryData(keys.research(ref), r),
  });
}

export const useJobStatus = () =>
  useQuery({
    queryKey: keys.status,
    queryFn: () => commands.integrationsStatus(),
    refetchInterval: 15_000,
  });

// ---- mutations ----

// A sign-in the user cancelled is not a failure worth a toast.
const useAction = moduleAction(keys.all, { quiet: isSignInCancelled });

/** Sign in with the default browser. Resolves once Google redirects back (up to five minutes). */
export const useConnectGoogle = () =>
  useAction(
    (loginHint: string | undefined) => commands.integrationsGoogleConnect(loginHint ?? null, null),
    "Google account connected.",
  );

/**
 * Sign in from any browser on this Mac: the backend does not open a browser and
 * instead emits the consent link as `events.integrationsGoogleConnectLink`
 * (listen with `useGoogleConnectLink` before calling).
 */
export const useConnectGoogleElsewhere = () =>
  useAction(
    (loginHint: string | undefined) =>
      commands.integrationsGoogleConnect(loginHint ?? null, false),
    "Google account connected.",
  );

/** Stop waiting for a Google sign-in. Resolves true when one was waiting. */
export const useCancelGoogleConnect = () => {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: () => commands.integrationsGoogleConnectCancel(),
    onError: (e) => toast.error(errorMessage(e)),
    onSettled: () => qc.invalidateQueries({ queryKey: [...keys.all, "connect-waiting"] }),
  });
};

/**
 * Whether the backend is waiting for a Google sign-in, whichever screen
 * started it. The one source of truth for "waiting", so leaving and coming
 * back to Settings still shows the wait and its Cancel button.
 */
export const useGoogleConnectWaiting = () =>
  useQuery({
    queryKey: [...keys.all, "connect-waiting"],
    queryFn: () => commands.integrationsGoogleConnectWaiting(),
    refetchInterval: 2000,
  });

/** The consent link the backend emits for "another browser" sign-ins. */
export type ConnectLink = PayloadOf<typeof events.integrationsGoogleConnectLink>;

/** Calls `handler` with each consent link the backend emits for "another browser" sign-ins. */
export function useGoogleConnectLink(handler: (link: ConnectLink) => void) {
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let cancelled = false;
    events.integrationsGoogleConnectLink.listen((e) => handler(e.payload)).then((fn) => {
      if (cancelled) fn();
      else unlisten = fn;
    });
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, [handler]);
}

export const useDisconnectGoogle = () =>
  useAction((email: string) => commands.integrationsGoogleDisconnect(email), "Account disconnected.");

export type AccountPatch = Partial<Pick<GoogleAccount, "color" | "calendarEnabled" | "mailEnabled" | "mailAiEnabled">>;
export const useUpdateAccount = () =>
  useAction((p: { email: string } & AccountPatch) => commands.integrationsGoogleUpdateAccount(p.email, p.color ?? null, p.calendarEnabled ?? null, p.mailEnabled ?? null, p.mailAiEnabled ?? null));

export const useUpdateCalendar = () =>
  useAction((p: { account: string; calendarId: string; visible?: boolean; color?: string }) =>
    commands.integrationsCalendarUpdate(p.account, p.calendarId, p.visible ?? null, p.color ?? null),
  );

export const useSyncCalendars = () =>
  useAction(() => commands.integrationsCalendarSync(), "Calendars refreshed.");

export const useSubscribeIcs = () =>
  useAction(
    (p: { url: string; name?: string }) => commands.integrationsIcsSubscribe(p.url, p.name ?? null),
    "Calendar subscribed.",
  );

export const useRenameIcs = () =>
  useAction((p: { id: string; name: string }) => commands.integrationsIcsRename(p.id, p.name));

export const useRemoveIcs = () =>
  useAction((id: string) => commands.integrationsIcsRemove(id), "Subscription removed.");

export const useSyncIcs = () =>
  useAction((id: string) => commands.integrationsIcsSync(id), "Calendar refreshed.");

export const useSyncMail = () => useAction(() => commands.integrationsMailSync(), "Mail refreshed.");

export const useGenerateMailDigest = () =>
  useAction((day: string) => commands.integrationsMailDigestGenerate(day), "Mail digest ready.");

export const useRefreshNews = () =>
  useAction(() => commands.integrationsNewsRefresh(), "News refreshed.");

export const useGenerateBriefing = () =>
  useAction((day: string) => commands.integrationsNewsBriefingGenerate(day), "AI briefing ready.");

export const useSetSourceEnabled = () =>
  useAction((p: { id: string; enabled: boolean }) => commands.integrationsNewsSourceSetEnabled(p.id, p.enabled));

export const useAddSource = () =>
  useAction(
    (p: { name: string; url: string; kind: FeedKind }) => commands.integrationsNewsSourceAdd(p.name, p.url, p.kind),
    "Feed added.",
  );

export const useDeleteSource = () =>
  useAction((id: string) => commands.integrationsNewsSourceDelete(id), "Feed removed.");

/** Run a palette command action with toasts (outside React hooks). */
export async function runCommand(label: string, fn: () => Promise<unknown>) {
  const id = toast.loading(`${label}…`);
  try {
    await fn();
    toast.success(`${label} done.`, { id });
  } catch (e) {
    toast.error(errorMessage(e), { id });
  }
}
