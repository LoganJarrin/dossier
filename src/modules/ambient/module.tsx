import { lazy } from "react";
import type { DossierModule } from "@/app/types";
import { setupMainWindow } from "./bridge";

const AmbientSettings = lazy(() => import("./AmbientSettings").then((m) => ({ default: m.AmbientSettings })));

/** Menu bar item, notch box and quick capture (their own pages: notch.html, capture.html) plus the Settings block. */
export const ambientModule: DossierModule = {
  id: "ambient",
  routes: [],
  setupMainWindow,
  settings: { title: "Menu bar & notch", order: 0, Component: AmbientSettings },
};
