import { lazy } from "react";
import { Lazy } from "@/app/Lazy";
import { Navigate } from "react-router";
import { Dumbbell } from "lucide-react";
import type { DossierModule, PaletteCommand } from "@/app/types";
import { ConsistencyWidget, TodayTrainingWidget } from "./widgets";
import { useTraining } from "./store";

const TrainingSettings = lazy(() => import("./settings/TrainingSettings").then((m) => ({ default: m.TrainingSettings })));

const TrainingPage = lazy(() => import("./pages/TrainingPage").then((m) => ({ default: m.TrainingPage })));
const TodayTab = lazy(() => import("./tabs/TodayTab").then((m) => ({ default: m.TodayTab })));
const LogTab = lazy(() => import("./tabs/LogTab").then((m) => ({ default: m.LogTab })));
const ProgramTab = lazy(() => import("./tabs/ProgramTab").then((m) => ({ default: m.ProgramTab })));
const ProgressionTab = lazy(() => import("./tabs/ProgressionTab").then((m) => ({ default: m.ProgressionTab })));
const DietTab = lazy(() => import("./tabs/DietTab").then((m) => ({ default: m.DietTab })));
const BodyTab = lazy(() => import("./tabs/BodyTab").then((m) => ({ default: m.BodyTab })));
const ProgressTab = lazy(() => import("./tabs/ProgressTab").then((m) => ({ default: m.ProgressTab })));
const HistoryTab = lazy(() => import("./tabs/HistoryTab").then((m) => ({ default: m.HistoryTab })));

/** Every Training tab, in order: the routes, the tab bar and the palette all come from this. */
const TABS = [
  { to: "today", label: "Today", element: <Lazy><TodayTab /></Lazy> },
  { to: "log", label: "Log", element: <Lazy><LogTab /></Lazy> },
  { to: "program", label: "Program", element: <Lazy><ProgramTab /></Lazy> },
  { to: "progression", label: "Progression", element: <Lazy><ProgressionTab /></Lazy> },
  { to: "diet", label: "Diet", element: <Lazy><DietTab /></Lazy> },
  { to: "body", label: "Body", element: <Lazy><BodyTab /></Lazy> },
  { to: "progress", label: "Progress", element: <Lazy><ProgressTab /></Lazy> },
  { to: "history", label: "History", element: <Lazy><HistoryTab /></Lazy> },
];

const tabCommands: PaletteCommand[] = TABS.map((t) => ({
  id: `training-${t.to}`,
  label: `Training: ${t.label}`,
  group: "Training",
  keywords: ["workout", "gym", t.to],
  run: ({ navigate }) => navigate(`/training/${t.to}`),
}));

export const workoutsModule: DossierModule = {
  id: "workouts",
  routes: [
    {
      path: "training",
      element: <Lazy><TrainingPage tabs={TABS} /></Lazy>,
      children: [{ index: true, element: <Navigate to="today" replace /> }, ...TABS.map((t) => ({ path: t.to, element: t.element }))],
    },
  ],
  nav: [{ to: "/training", label: "Training", icon: Dumbbell, order: 40 }],
  widgets: [
    { id: "workouts-today", span: 1, order: 40, Component: TodayTrainingWidget },
    { id: "workouts-consistency", span: 1, order: 41, Component: ConsistencyWidget },
  ],
  commands: [
    {
      id: "training-log-today",
      label: "Log today's workout",
      group: "Training",
      keywords: ["sets", "lift", "gym"],
      run: ({ navigate }) => {
        useTraining.getState().goToday();
        navigate("/training/log");
      },
    },
    {
      id: "training-weigh-in",
      label: "Log bodyweight",
      group: "Training",
      keywords: ["weight", "scale"],
      run: ({ navigate }) => {
        useTraining.getState().goToday();
        navigate("/training/body");
      },
    },
    ...tabCommands,
    {
      id: "training-import",
      label: "Training: import a backup",
      group: "Training",
      keywords: ["import", "backup", "json", "postgres", "neon"],
      run: ({ navigate }) => navigate("/settings"),
    },
  ],
  settings: { title: "Training", order: 40, Component: TrainingSettings },
};
