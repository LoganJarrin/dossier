import "@/lib/us-locale";
import React, { type ReactNode } from "react";
import ReactDOM from "react-dom/client";
import { initTheme } from "@/lib/theme";
import "@/index.css";

/**
 * Mount one ambient window (notch, quick capture) on its own page, without the
 * router, the module registry or the shell. Both windows are transparent.
 */
export function mountAmbientWindow(view: ReactNode) {
  initTheme();
  const root = document.getElementById("root") as HTMLElement;
  for (const el of [document.documentElement, document.body, root]) el.style.setProperty("background", "transparent");
  ReactDOM.createRoot(root).render(<React.StrictMode>{view}</React.StrictMode>);
}
