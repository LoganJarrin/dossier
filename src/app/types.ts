import type { QueryClient } from "@tanstack/react-query";
import type { ComponentType, Ref } from "react";
import type { LucideIcon } from "lucide-react";
import type { RouteObject } from "react-router";

export interface NavItem {
  to: string;
  label: string;
  icon: LucideIcon;
  /** Optional live badge (e.g. review count). */
  Badge?: ComponentType;
  order: number;
}

export interface HomeWidget {
  id: string;
  /** Column span in the two-column Home grid. */
  span?: 1 | 2;
  order: number;
  Component: ComponentType;
}

export interface PaletteCommand {
  id: string;
  label: string;
  group: string;
  keywords?: string[];
  run: (ctx: { navigate: (to: string) => void }) => void;
}

export interface PaletteSearchProps {
  /** The palette's current input. */
  query: string;
  /** Close the palette and go to an in-app route. */
  go: (to: string) => void;
  /** Close the palette and stay on the current page (e.g. to open an email in the reader sheet). */
  close: () => void;
  /**
   * Set by the search so ⌘Enter on one of its items (by cmdk value) can open
   * it without closing the palette. Returns true when it handled the value.
   */
  backgroundRef: { current: ((value: string) => boolean) | null };
}

/** A titled block on the Settings page, placed by `order`. */
export interface ModuleSettings {
  title: string;
  order: number;
  Component: ComponentType;
}

/** What each feature module contributes to the shell. */
export interface DossierModule {
  id: string;
  routes: RouteObject[];
  /** Runs once in the main window at startup. */
  setupMainWindow?: (ctx: { navigate: (to: string) => unknown; queryClient: QueryClient }) => void;
  nav?: NavItem[];
  widgets?: HomeWidget[];
  commands?: PaletteCommand[];
  /** Extra sidebar sections rendered under the main nav (e.g. Projects). */
  SidebarSection?: ComponentType;
  /** Items rendered in the left of the bottom status bar. */
  StatusItem?: ComponentType;
  /** Keeps this module's cached data fresh from backend events; the shell mounts it once for the whole session. */
  useLive?: () => void;
  /** The Home composer that sits on the hero seam (agents module). */
  Composer?: ComponentType<{ inputRef?: Ref<HTMLTextAreaElement> }>;
  /** Search results rendered in the ⌘K palette while typing (home module). */
  PaletteSearch?: ComponentType<PaletteSearchProps>;
  /** App-wide overlays mounted once by the shell (e.g. the mail reader sheet). */
  Overlay?: ComponentType;
  /** Titled blocks on the Settings page (one, or several for a module with more to configure). */
  settings?: ModuleSettings | ModuleSettings[];
}
