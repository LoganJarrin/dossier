import { lazy } from "react";
import { Lazy } from "@/app/Lazy";
import { HardDrive } from "lucide-react";
import type { DossierModule } from "@/app/types";
import { StorageStatus, StorageWidget } from "./widgets";

const StorageSettings = lazy(() => import("./StorageSettings").then((m) => ({ default: m.StorageSettings })));

const StoragePage = lazy(() => import("./StoragePage").then((m) => ({ default: m.StoragePage })));

/** What fills the disk, what is safe to remove, and when to clean up. */
export const storageModule: DossierModule = {
  id: "storage",
  routes: [{ path: "storage", element: <Lazy><StoragePage /></Lazy> }],
  nav: [{ to: "/storage", label: "Storage", icon: HardDrive, order: 80 }],
  widgets: [{ id: "storage.free", span: 1, order: 85, Component: StorageWidget }],
  commands: [
    {
      id: "storage-open",
      label: "Open storage",
      group: "Storage",
      keywords: ["disk", "space", "clean", "cleanup", "cache", "free", "storage"],
      run: ({ navigate }) => navigate("/storage"),
    },
  ],
  StatusItem: StorageStatus,
  settings: { title: "Storage", order: 80, Component: StorageSettings },
};
