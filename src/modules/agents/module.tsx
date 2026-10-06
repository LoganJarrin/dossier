import { lazy } from "react";
import { Lazy } from "@/app/Lazy";
import { Activity, Bot, GitBranch, Inbox } from "lucide-react";
import type { DossierModule } from "@/app/types";
import { Composer } from "./components/Composer";
import { SidebarProjects } from "./components/SidebarProjects";
import { StatusItem } from "./components/StatusItem";
import { useReviewInbox } from "./hooks";
import { GitActivityWidget } from "./widgets/GitActivity";
import { NeedsYouWidget } from "./widgets/NeedsYou";
import { PullRequestsWidget } from "./widgets/PullRequests";
import { RemoteSessionsWidget } from "./widgets/RemoteSessions";
import { WorkingNowWidget } from "./widgets/WorkingNow";
import { useAgentsEventBridge } from "./hooks";

const RepoSettings = lazy(() => import("./settings/RepoSettings").then((m) => ({ default: m.RepoSettings })));
const MailAutomationSettings = lazy(() => import("./mailAuto/MailAutomationSettings").then((m) => ({ default: m.MailAutomationSettings })));
const DependabotSettings = lazy(() => import("./dependabot/DependabotSettings").then((m) => ({ default: m.DependabotSettings })));
const CiWatchSettings = lazy(() => import("./ciWatch/CiWatchSettings").then((m) => ({ default: m.CiWatchSettings })));
const HelpSettings = lazy(() => import("./help/HelpSettings").then((m) => ({ default: m.HelpSettings })));
const ScheduledPromptsSettings = lazy(() => import("./schedules/ScheduledPromptsSettings").then((m) => ({ default: m.ScheduledPromptsSettings })));
const ControlSettings = lazy(() => import("./control/ControlSettings").then((m) => ({ default: m.ControlSettings })));

const AgentsPage = lazy(() => import("./pages/AgentsPage").then((m) => ({ default: m.AgentsPage })));
const UsagePage = lazy(() => import("./usage/UsagePage").then((m) => ({ default: m.UsagePage })));
const ThreadPage = lazy(() => import("./pages/ThreadPage").then((m) => ({ default: m.ThreadPage })));
const ReviewPage = lazy(() => import("./pages/ReviewPage").then((m) => ({ default: m.ReviewPage })));
const WorktreesPage = lazy(() => import("./pages/WorktreesPage").then((m) => ({ default: m.WorktreesPage })));
const GithubStartPage = lazy(() => import("./pages/GithubStartPage").then((m) => ({ default: m.GithubStartPage })));
const RepoHistoryPage = lazy(() => import("./pages/RepoHistoryPage").then((m) => ({ default: m.RepoHistoryPage })));

function ReviewBadge() {
  const inbox = useReviewInbox();
  const n = inbox.data?.length ?? 0;
  if (n === 0) return null;
  return <span className="rounded-full bg-needs/15 px-1.5 font-mono text-[10.5px] text-needs tabular">{n}</span>;
}

export const agentsModule: DossierModule = {
  id: "agents",
  useLive: useAgentsEventBridge,
  routes: [
    { path: "agents", element: <Lazy><AgentsPage /></Lazy> },
    { path: "agents/usage", element: <Lazy><UsagePage /></Lazy> },
    { path: "agents/github", element: <Lazy><GithubStartPage /></Lazy> },
    { path: "agents/:threadId", element: <Lazy><ThreadPage /></Lazy> },
    { path: "review", element: <Lazy><ReviewPage /></Lazy> },
    { path: "worktrees", element: <Lazy><WorktreesPage /></Lazy> },
    { path: "repos/:repoId/history", element: <Lazy><RepoHistoryPage /></Lazy> },
  ],
  nav: [
    { to: "/review", label: "Review", icon: Inbox, order: 10, Badge: ReviewBadge },
    { to: "/agents", label: "Agents", icon: Bot, order: 11 },
    { to: "/worktrees", label: "Worktrees", icon: GitBranch, order: 12 },
    { to: "/agents/usage", label: "Usage", icon: Activity, order: 12.5 },
  ],
  widgets: [
    { id: "agents.working", span: 1, order: 10, Component: WorkingNowWidget },
    { id: "agents.prs", span: 1, order: 11, Component: PullRequestsWidget },
    { id: "agents.activity", span: 2, order: 12, Component: GitActivityWidget },
    { id: "agents.needs", span: 1, order: 13, Component: NeedsYouWidget },
    { id: "agents.remote", span: 1, order: 14, Component: RemoteSessionsWidget },
  ],
  commands: [
    { id: "agents.new", label: "New agent task", group: "Agents", keywords: ["agent", "task", "claude"], run: ({ navigate }) => navigate("/") },
    { id: "agents.threads", label: "Go to thread…", group: "Agents", keywords: ["thread", "agent", "session"], run: ({ navigate }) => navigate("/agents") },
    { id: "agents.review", label: "Open review queue", group: "Agents", keywords: ["review", "diff"], run: ({ navigate }) => navigate("/review") },
    { id: "agents.issue", label: "Start thread from GitHub issue…", group: "Agents", keywords: ["issue", "github", "fix", "thread"], run: ({ navigate }) => navigate("/agents/github?tab=issues") },
    { id: "agents.workOnPr", label: "Work on pull request…", group: "Agents", keywords: ["pr", "pull request", "github", "branch", "thread"], run: ({ navigate }) => navigate("/agents/github?tab=prs") },
    { id: "agents.usage", label: "Agent usage by repository", group: "Agents", keywords: ["usage", "tokens", "time", "cost"], run: ({ navigate }) => navigate("/agents/usage") },
  ],
  SidebarSection: SidebarProjects,
  StatusItem,
  Composer,
  settings: [
    { title: "Repositories & agents", order: 10, Component: RepoSettings },
    { title: "Scheduled prompts", order: 30, Component: ScheduledPromptsSettings },
    { title: "Mail automations", order: 31, Component: MailAutomationSettings },
    { title: "Dependabot", order: 32, Component: DependabotSettings },
    { title: "CI failures", order: 33, Component: CiWatchSettings },
    { title: "Help requests", order: 34, Component: HelpSettings },
    { title: "Local API & dossier command", order: 35, Component: ControlSettings },
  ],
};
