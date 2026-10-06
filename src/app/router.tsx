import { lazy } from "react";
import { createHashRouter } from "react-router";
import { Shell } from "./Shell";
import { Lazy } from "./Lazy";
import { MODULES } from "./registry";
import { HomePage } from "@/modules/home/HomePage";

const SettingsPage = lazy(() => import("@/pages/Settings").then((m) => ({ default: m.SettingsPage })));

export const router = createHashRouter([
  {
    path: "/",
    element: <Shell />,
    children: [
      { index: true, element: <HomePage /> },
      { path: "settings/*", element: <Lazy><SettingsPage /></Lazy> },
      ...MODULES.flatMap((m) => m.routes),
    ],
  },
]);
