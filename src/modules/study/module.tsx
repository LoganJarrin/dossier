import { lazy } from "react";
import { Lazy } from "@/app/Lazy";
import { GraduationCap } from "lucide-react";
import type { DossierModule } from "@/app/types";
import { useStudyLive } from "./api";
import { StudyLayout } from "./StudyLayout";
import { SatWidget, StudyTodayWidget } from "./widgets";

const StudySettings = lazy(() => import("./StudySettings").then((m) => ({ default: m.StudySettings })));

const TodayPage = lazy(() => import("./pages/TodayPage").then((m) => ({ default: m.TodayPage })));
const PlanPage = lazy(() => import("./pages/PlanPage").then((m) => ({ default: m.PlanPage })));
const CalendarPage = lazy(() => import("./pages/CalendarPage").then((m) => ({ default: m.CalendarPage })));
const SatPage = lazy(() => import("./pages/SatPage").then((m) => ({ default: m.SatPage })));
const CoursesPage = lazy(() => import("./pages/CoursesPage").then((m) => ({ default: m.CoursesPage })));
const BuildPage = lazy(() => import("./pages/BuildPage").then((m) => ({ default: m.BuildPage })));
const AppsPage = lazy(() => import("./pages/AppsPage").then((m) => ({ default: m.AppsPage })));
const ReviewPage = lazy(() => import("./pages/ReviewPage").then((m) => ({ default: m.ReviewPage })));
const ResourcesPage = lazy(() => import("./pages/ResourcesPage").then((m) => ({ default: m.ResourcesPage })));

/** Every Study page, in order: the routes and the sub-nav both come from this. */
const PAGES = [
  { path: "", label: "Today", element: <Lazy><TodayPage /></Lazy> },
  { path: "plan", label: "The Plan", element: <Lazy><PlanPage /></Lazy> },
  { path: "calendar", label: "Calendar", element: <Lazy><CalendarPage /></Lazy> },
  { path: "sat", label: "SAT", element: <Lazy><SatPage /></Lazy> },
  { path: "courses", label: "Courses", element: <Lazy><CoursesPage /></Lazy> },
  { path: "build", label: "Build", element: <Lazy><BuildPage /></Lazy> },
  { path: "applications", label: "Applications", element: <Lazy><AppsPage /></Lazy> },
  { path: "review", label: "Weekly Review", element: <Lazy><ReviewPage /></Lazy> },
  { path: "resources", label: "Resources", element: <Lazy><ResourcesPage /></Lazy> },
];

/** The study plan: today's blocks, SAT, courses, build, applications and the weekly review. */
export const studyModule: DossierModule = {
  id: "study",
  routes: [
    {
      path: "study",
      element: <StudyLayout pages={PAGES} />,
      children: PAGES.map((p) => (p.path ? { path: p.path, element: p.element } : { index: true, element: p.element })),
    },
  ],
  nav: [{ to: "/study", label: "Study", icon: GraduationCap, order: 41 }],
  widgets: [
    { id: "study-today", span: 1, order: 40, Component: StudyTodayWidget },
    { id: "study-sat", span: 1, order: 41, Component: SatWidget },
  ],
  commands: [
    {
      id: "study-log-sat-miss",
      label: "Log SAT miss",
      group: "Study",
      keywords: ["sat", "error", "miss", "wrong"],
      run: ({ navigate }) => navigate("/study/sat?log=1"),
    },
    {
      id: "study-log-tutor-session",
      label: "Log tutor session",
      group: "Study",
      keywords: ["tutor", "claude", "session", "summary", "paste", "retry"],
      run: ({ navigate }) => navigate("/study?tutor=1"),
    },
    {
      id: "study-weekly-review",
      label: "Open weekly review",
      group: "Study",
      keywords: ["review", "sunday", "week"],
      run: ({ navigate }) => navigate("/study/review"),
    },
    {
      id: "study-connect-calendar",
      label: "Connect your school calendar",
      group: "Study",
      keywords: ["ics", "google", "calendar", "school", "timetable", "import"],
      run: ({ navigate }) => navigate("/settings"),
    },
  ],
  useLive: useStudyLive,
  settings: { title: "Study", order: 40, Component: StudySettings },
};
