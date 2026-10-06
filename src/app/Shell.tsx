import { Outlet, useLocation } from "react-router";
import { Toaster } from "@/components/ui/sonner";
import { TooltipProvider } from "@/components/ui/tooltip";
import { Sidebar } from "./Sidebar";
import { StatusBar } from "./StatusBar";
import { CommandPalette } from "./CommandPalette";
import { TopBar } from "./TopBar";
import { LIVE_HOOKS, OVERLAYS } from "./registry";

export function Shell() {
  const { pathname } = useLocation();
  // Home keeps its hero full-bleed: the bar floats over it and scrolls away.
  // Every other page gets the bar in flow, so `h-full` pages still fit.
  const floating = pathname === "/" || pathname === "";
  return (
    <TooltipProvider delayDuration={300}>
      <div className="flex h-full flex-col">
        <div className="flex min-h-0 flex-1">
          <Sidebar />
          <main className="flex min-w-0 flex-1 flex-col">
            {!floating && <TopBar floating={false} />}
            <div className="relative min-h-0 flex-1 overflow-y-auto">
              {floating && <TopBar floating />}
              <Outlet />
            </div>
          </main>
        </div>
        <StatusBar />
      </div>
      <LiveUpdates />
      <CommandPalette />
      {OVERLAYS.map((Overlay, i) => (
        <Overlay key={i} />
      ))}
      <Toaster position="bottom-right" />
    </TooltipProvider>
  );
}

/** Mounts every module's live-update hook once (the list never changes at runtime). */
function LiveUpdates() {
  for (const useLive of LIVE_HOOKS) useLive();
  return null;
}
