import { lazy } from "react";
import { Lazy } from "@/app/Lazy";
import { CalendarDays, Loader2, Mail, Newspaper } from "lucide-react";
import type { DossierModule } from "@/app/types";
import { today } from "@/lib/ipc";
import { runCommand, useIntegrationsLive, useJobStatus } from "./api";
import { ascCheckNow } from "./appstore/api";
import { AppStoreWidget } from "./appstore/AppStoreWidget";
import { MessageSheet } from "./mail/reader/MessageSheet";
import { BriefingWidget, MailDigestWidget, TodayWidget } from "./widgets";
import { commands } from "@/lib/bindings";

const ConnectedAccounts = lazy(() => import("./settings/ConnectedAccounts").then((m) => ({ default: m.ConnectedAccounts })));

const CalendarPage = lazy(() => import("./calendar/CalendarPage").then((m) => ({ default: m.CalendarPage })));
const MailPage = lazy(() => import("./mail/MailPage").then((m) => ({ default: m.MailPage })));
const NewsPage = lazy(() => import("./news/NewsPage").then((m) => ({ default: m.NewsPage })));

const LABELS: Record<string, string> = {
  calendar: "calendars",
  mail: "mail",
  news: "news",
  mail_digest: "mail digest",
  news_briefing: "AI briefing",
  appstore: "App Store status",
};

/** Status bar: shows background syncs while they run. */
function SyncStatus() {
  const running = (useJobStatus().data?.jobs ?? []).filter((j) => j.running);
  if (running.length === 0) return null;
  return (
    <span className="flex items-center gap-1.5">
      <Loader2 className="size-3 animate-spin" />
      Syncing {running.map((j) => LABELS[j.kind] ?? j.kind).join(", ")}
    </span>
  );
}

export const integrationsModule: DossierModule = {
  id: "integrations",
  useLive: useIntegrationsLive,
  routes: [
    { path: "calendar", element: <Lazy><CalendarPage /></Lazy> },
    { path: "mail", element: <Lazy><MailPage /></Lazy> },
    { path: "news", element: <Lazy><NewsPage /></Lazy> },
  ],
  nav: [
    { to: "/calendar", label: "Calendar", icon: CalendarDays, order: 30 },
    { to: "/mail", label: "Mail", icon: Mail, order: 31 },
    { to: "/news", label: "AI news", icon: Newspaper, order: 32 },
  ],
  Overlay: MessageSheet,
  widgets: [
    { id: "integrations.today", span: 1, order: 30, Component: TodayWidget },
    { id: "integrations.mail", span: 1, order: 31, Component: MailDigestWidget },
    { id: "integrations.briefing", span: 2, order: 32, Component: BriefingWidget },
    { id: "integrations.appstore", span: 1, order: 33, Component: AppStoreWidget },
  ],
  commands: [
    {
      id: "integrations.refresh-calendars",
      label: "Refresh calendars",
      group: "Integrations",
      keywords: ["google", "cal.com", "sync", "events"],
      run: () => void runCommand("Refreshing calendars", () => commands.integrationsCalendarSync()),
    },
    {
      id: "integrations.mail-digest",
      label: "Generate mail digest",
      group: "Integrations",
      keywords: ["gmail", "email", "summary"],
      run: ({ navigate }) => {
        navigate("/mail");
        void runCommand("Writing mail digest", () => commands.integrationsMailDigestGenerate(today()));
      },
    },
    {
      id: "integrations.ai-briefing",
      label: "Generate AI briefing",
      group: "Integrations",
      keywords: ["news", "summary", "ai"],
      run: ({ navigate }) => {
        navigate("/news");
        void runCommand("Writing AI briefing", () => commands.integrationsNewsBriefingGenerate(today()));
      },
    },
    {
      id: "integrations.appstore-check",
      label: "Check App Store status",
      group: "Integrations",
      keywords: ["app store connect", "testflight", "review", "build", "ios"],
      run: () => void runCommand("Checking App Store Connect", ascCheckNow),
    },
  ],
  StatusItem: SyncStatus,
  settings: { title: "Connected accounts", order: 30, Component: ConnectedAccounts },
};
