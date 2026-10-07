import { lazy } from "react";
import { Lazy } from "@/app/Lazy";
import { CalendarRange } from "lucide-react";
import type { DossierModule } from "@/app/types";
import { DailyBrief } from "./brief/DailyBrief";
import { PaletteSearch } from "./PaletteSearch";
import { useBriefLive } from "./api";

const SkySettings = lazy(() => import("./hero/SkySettings").then((m) => ({ default: m.SkySettings })));
const BriefSettings = lazy(() => import("./BriefSettings").then((m) => ({ default: m.BriefSettings })));

const WeekPage = lazy(() => import("./week/WeekPage").then((m) => ({ default: m.WeekPage })));

/**
 * Home: the Daily Brief (first Home widget, full width), the Weekly Review at
 * `/week` (agents already own `/review` for diffs) and universal ⌘K search.
 */
export const homeModule: DossierModule = {
  id: "home",
  useLive: useBriefLive,
  routes: [{ path: "week", element: <Lazy><WeekPage /></Lazy> }],
  nav: [{ to: "/week", label: "Week", icon: CalendarRange, order: 13 }],
  widgets: [{ id: "home.brief", span: 2, order: 0, Component: DailyBrief }],
  commands: [
    {
      id: "home-weekly-review",
      label: "Weekly review",
      group: "Home",
      keywords: ["week", "review", "reflection", "sunday", "summary"],
      run: ({ navigate }) => navigate("/week"),
    },
  ],
  PaletteSearch,
  settings: [
    { title: "Lighthouse sky", order: -19, Component: SkySettings },
    { title: "Daily brief", order: 5, Component: BriefSettings },
  ],
};
