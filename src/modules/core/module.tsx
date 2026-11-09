import { lazy } from "react";
import type { DossierModule } from "@/app/types";

const AppearanceSettings = lazy(() => import("./AppearanceSettings").then((m) => ({ default: m.AppearanceSettings })));
const AboutSettings = lazy(() => import("./AboutSettings").then((m) => ({ default: m.AboutSettings })));
const QuietHoursSettings = lazy(() => import("./QuietHoursSettings").then((m) => ({ default: m.QuietHoursSettings })));

/** App-wide settings with no feature of their own. */
export const coreModule: DossierModule = {
  id: "core",
  routes: [],
  settings: [
    { title: "Appearance", order: -20, Component: AppearanceSettings },
    { title: "Quiet hours", order: -10, Component: QuietHoursSettings },
    { title: "About", order: 1000, Component: AboutSettings },
  ],
};
