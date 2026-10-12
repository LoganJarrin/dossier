import { lazy } from "react";
import type { DossierModule } from "@/app/types";
import { BackupWidget } from "./BackupWidget";

const BackupSettings = lazy(() => import("./BackupSettings").then((m) => ({ default: m.BackupSettings })));

/**
 * Daily database backups. The Home widget renders nothing unless the newest
 * backup is over three days old; the Settings block holds everything else.
 */
export const backupModule: DossierModule = {
  id: "backup",
  routes: [],
  widgets: [{ id: "backup.status", span: 2, order: 90, Component: BackupWidget }],
  settings: { title: "Backups", order: 50, Component: BackupSettings },
};
