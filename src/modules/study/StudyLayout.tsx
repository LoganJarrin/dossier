import { NavLink, Outlet } from "react-router";
import { cn } from "@/lib/utils";

/** A sub-nav entry: its path under /study ("" for Today) and its label. */
export type StudyPageLink = { path: string; label: string };

const link = ({ isActive }: { isActive: boolean }) =>
  cn(
    "flex h-7 items-center rounded-md px-2.5 text-[12.5px] text-muted-foreground transition-colors hover:bg-accent hover:text-foreground",
    isActive && "bg-accent text-foreground",
  );

/** Study's left sub-nav; every page renders into the outlet beside it. */
export function StudyLayout({ pages }: { pages: readonly StudyPageLink[] }) {
  return (
    <div className="flex min-h-full">
      <nav aria-label="Study" className="sticky top-0 h-screen w-[168px] shrink-0 border-r px-2 pt-12">
        <p className="micro-label mb-2 px-2.5">Study</p>
        <div className="space-y-0.5">
          {pages.map((p) => (
            <NavLink key={p.path} to={p.path ? `/study/${p.path}` : "/study"} end={!p.path} className={link}>
              {p.label}
            </NavLink>
          ))}
        </div>
      </nav>
      <div className="min-w-0 flex-1">
        <Outlet />
      </div>
    </div>
  );
}
