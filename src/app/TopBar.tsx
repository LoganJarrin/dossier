import { Fragment } from "react";
import { Link, useLocation } from "react-router";
import { Home, Settings, type LucideIcon } from "lucide-react";
import { cn } from "@/lib/utils";
import { NAV } from "./registry";

type Crumb = { to: string; label: string; icon: LucideIcon };

const HOME: Crumb = { to: "/", label: "Home", icon: Home };

/** Home, then the nav entry whose route owns the current path (longest match). */
function crumbsFor(pathname: string): Crumb[] {
  if (pathname === "/" || pathname === "") return [HOME];
  if (pathname.startsWith("/settings")) return [HOME, { to: "/settings", label: "Settings", icon: Settings }];
  const owner = NAV.filter((n) => pathname === n.to || pathname.startsWith(`${n.to}/`)).sort(
    (a, b) => b.to.length - a.to.length,
  )[0];
  return owner ? [HOME, { to: owner.to, label: owner.label, icon: owner.icon }] : [HOME];
}

/**
 * Slim window bar with a breadcrumb. The bar itself is the Tauri drag region;
 * the links stay clickable. `floating` (Home) lays it over the hero in white;
 * otherwise it sits in flow above the page header. Search lives in the
 * sidebar's ⌘K pill, so the bar does not repeat it.
 */
export function TopBar({ floating }: { floating: boolean }) {
  const { pathname } = useLocation();
  const onHome = floating;
  const crumbs = crumbsFor(pathname);
  return (
    <div
      data-tauri-drag-region
      className={cn(
        "z-20 flex h-10 items-center gap-1.5 px-6 text-[13px]",
        onHome
          ? "absolute inset-x-0 top-0 text-white/75 [text-shadow:0_1px_6px_rgba(0,0,0,.45)]"
          : "shrink-0 border-b bg-background text-muted-foreground",
      )}
    >
      <nav data-tauri-drag-region aria-label="Breadcrumb" className="flex min-w-0 items-center gap-1.5">
        {crumbs.map(({ to, label, icon: Icon }, i) => {
          const last = i === crumbs.length - 1;
          return (
            <Fragment key={to}>
              {i > 0 && (
                <span data-tauri-drag-region aria-hidden className="opacity-50">
                  /
                </span>
              )}
              <Link
                to={to}
                aria-current={last ? "page" : undefined}
                className={cn(
                  "flex min-w-0 items-center gap-1.5 rounded-md px-1 py-0.5 transition-colors",
                  onHome ? "hover:text-white" : "hover:text-foreground",
                  last && !onHome && "text-foreground",
                )}
              >
                <Icon className="size-3.5 shrink-0 opacity-80" />
                <span className="truncate">{label}</span>
              </Link>
            </Fragment>
          );
        })}
      </nav>
    </div>
  );
}
