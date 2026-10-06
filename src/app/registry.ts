import type { DossierModule } from "./types";
import { agentsModule } from "@/modules/agents/module";
import { coreModule } from "@/modules/core/module";
import { homeModule } from "@/modules/home/module";
import { notesModule } from "@/modules/notes/module";
import { integrationsModule } from "@/modules/integrations/module";
import { workoutsModule } from "@/modules/workouts/module";
import { studyModule } from "@/modules/study/module";
import { ambientModule } from "@/modules/ambient/module";
import { backupModule } from "@/modules/backup/module";
import { connectorModule } from "@/modules/connector/module";
import { storageModule } from "@/modules/storage/module";

export const MODULES: DossierModule[] = [
  coreModule,
  homeModule,
  agentsModule,
  notesModule,
  integrationsModule,
  workoutsModule,
  studyModule,
  ambientModule,
  backupModule,
  connectorModule,
  storageModule,
];

export const NAV = MODULES.flatMap((m) => m.nav ?? []).sort((a, b) => a.order - b.order);
export const WIDGETS = MODULES.flatMap((m) => m.widgets ?? []).sort((a, b) => a.order - b.order);
export const COMMANDS = MODULES.flatMap((m) => m.commands ?? []);
export const SIDEBAR_SECTIONS = MODULES.flatMap((m) => (m.SidebarSection ? [m.SidebarSection] : []));
export const LIVE_HOOKS = MODULES.flatMap((m) => (m.useLive ? [m.useLive] : []));
export const STATUS_ITEMS = MODULES.flatMap((m) => (m.StatusItem ? [m.StatusItem] : []));
export const COMPOSER = MODULES.find((m) => m.Composer)?.Composer;
export const OVERLAYS = MODULES.flatMap((m) => (m.Overlay ? [m.Overlay] : []));
export const PALETTE_SEARCH = MODULES.find((m) => m.PaletteSearch)?.PaletteSearch;
export const SETTINGS = MODULES.flatMap((m) => (m.settings ? [m.settings].flat() : [])).sort(
  (a, b) => a.order - b.order,
);
