import { open, save } from "@tauri-apps/plugin-dialog";
import type { QueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import { errorMessage, today } from "@/lib/ipc";
import { api, type ImportReport } from "./api";
import { formatShort } from "./lib/dates";

/** Pick Google's `.ics`/`.zip` export (or calendar.json) and replace the school calendar. */
export async function importSchoolCalendar(qc: QueryClient): Promise<void> {
  const path = await open({
    multiple: false,
    directory: false,
    title: "Import school calendar file",
    filters: [{ name: "Calendar export", extensions: ["ics", "zip", "json"] }],
  });
  if (typeof path !== "string") return;
  try {
    const status = await api.importCalendar({ path, today: today() });
    await qc.invalidateQueries({ queryKey: ["study"] });
    toast.success(`Imported ${status.eventCount.toLocaleString()} events, through ${formatShort(status.lastDay)}.`);
  } catch (e) {
    toast.error(errorMessage(e));
  }
}

export type DataFormat = "convex" | "v1" | "dossier";

const FILTERS: Record<DataFormat, { name: string; extensions: string[] }> = {
  convex: { name: "Convex export", extensions: ["zip"] },
  v1: { name: "v1 localStorage blob", extensions: ["json", "txt"] },
  dossier: { name: "Dossier study export", extensions: ["json"] },
};

function summarise(r: ImportReport): string {
  const total = Object.values(r.imported).reduce((a, b) => a + b, 0);
  const skipped = r.skipped > 0 ? ` ${r.skipped} unusable rows were skipped.` : "";
  return `Imported ${total.toLocaleString()} rows.${skipped}`;
}

/** Replace all study data from another store. */
export async function importStudyData(qc: QueryClient, format: DataFormat): Promise<void> {
  const path = await open({ multiple: false, directory: false, title: "Import study data", filters: [FILTERS[format]] });
  if (typeof path !== "string") return;
  try {
    const report = await api.importData({ path, format, today: today() });
    await qc.invalidateQueries({ queryKey: ["study"] });
    toast.success(summarise(report));
  } catch (e) {
    toast.error(errorMessage(e));
  }
}

export async function exportStudyData(): Promise<void> {
  const path = await save({
    title: "Export study data",
    defaultPath: `dossier-study-${today()}.json`,
    filters: [{ name: "JSON", extensions: ["json"] }],
  });
  if (!path) return;
  try {
    const r = await api.exportJson(path);
    toast.success(`Saved ${Math.round(r.bytes / 1024).toLocaleString()} KB to ${r.path}.`);
  } catch (e) {
    toast.error(errorMessage(e));
  }
}
