import { lazy } from "react";
import type { DossierModule } from "@/app/types";

const ConnectorSettings = lazy(() => import("./ConnectorSettings").then((m) => ({ default: m.ConnectorSettings })));

/**
 * Claude connector publisher: Settings only. Study and calendar data is
 * pushed to the owner's Vercel connector; see src-tauri/src/modules/connector.
 */
export const connectorModule: DossierModule = {
  id: "connector",
  routes: [],
  settings: { title: "Claude connector", order: 35, Component: ConnectorSettings },
};
