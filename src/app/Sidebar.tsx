import { NavLink } from "react-router";
import { Home, Search, Settings } from "lucide-react";
import { cn } from "@/lib/utils";
import { NAV, SIDEBAR_SECTIONS } from "./registry";
import { usePalette } from "./CommandPalette";

const linkClass = ({ isActive }: { isActive: boolean }) =>
  cn(
    "flex h-8 items-center gap-2.5 rounded-md px-2.5 text-[13px] text-sidebar-foreground/85 transition-colors",
    "hover:bg-sidebar-accent hover:text-sidebar-accent-foreground",
    isActive && "bg-sidebar-accent text-sidebar-accent-foreground",
  );

export function Sidebar() {
  const openPalette = usePalette((s) => s.setOpen);
  return (
    <aside className="flex w-[244px] shrink-0 flex-col border-r border-sidebar-border bg-sidebar">
      {/* traffic-light inset + drag area */}
      <div data-tauri-drag-region className="h-11 shrink-0" />
      <div className="px-2.5">
        <button
          onClick={() => openPalette(true)}
          className="flex h-8 w-full items-center gap-2 rounded-md border border-sidebar-border bg-background/40 px-2.5 text-[13px] text-muted-foreground hover:text-foreground"
        >
          <Search className="size-3.5" />
          Search
          <kbd className="ml-auto rounded border border-sidebar-border px-1.5 font-mono text-[10.5px]">⌘K</kbd>
        </button>
      </div>
      <nav className="mt-3 space-y-0.5 px-2.5">
        <NavLink to="/" end className={linkClass}>
          <Home className="size-4 opacity-80" /> Home
        </NavLink>
        {NAV.map(({ to, label, icon: Icon, Badge }) => (
          <NavLink key={to} to={to} className={linkClass}>
            <Icon className="size-4 opacity-80" />
            {label}
            {Badge && (
              <span className="ml-auto">
                <Badge />
              </span>
            )}
          </NavLink>
        ))}
      </nav>
      <div className="mt-4 min-h-0 flex-1 overflow-y-auto px-2.5">
        {SIDEBAR_SECTIONS.map((Section, i) => (
          <Section key={i} />
        ))}
      </div>
      <div className="border-t border-sidebar-border p-2.5">
        <NavLink to="/settings" className={linkClass}>
          <Settings className="size-4 opacity-80" /> Settings
        </NavLink>
      </div>
    </aside>
  );
}
