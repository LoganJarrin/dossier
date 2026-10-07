import type { ImportStatus } from "../api-types";
import { formatShort } from "./dates";

/** Read live from a synced source (a Google calendar or an iCal subscription), not an imported file. */
export const isGoogle = (s: ImportStatus | null | undefined): boolean =>
  s?.source === "google" || s?.source === "ical-url";

const via = (s: ImportStatus) => (s.source === "ical-url" ? "iCal link" : "Google");

/** One line naming where the school calendar comes from and how far it reaches. */
export function sourceLine(s: ImportStatus | null | undefined): string {
  if (!s) return "No school calendar connected yet";
  if (isGoogle(s)) {
    const through = s.lastDay ? `, through ${formatShort(s.lastDay)}` : ", syncing…";
    return `Synced from ${via(s)} · ${s.fileName}${through}`;
  }
  return `School calendar imported ${formatShort(s.importedOn)}, through ${formatShort(s.lastDay)}`;
}

/** What to say when today is past the end of the school calendar. */
export function staleLine(s: ImportStatus): string {
  return isGoogle(s)
    ? `The ${via(s)} sync of ${s.fileName} only reaches ${formatShort(s.lastDay)}. Check it in Settings.`
    : `The imported school calendar ends on ${formatShort(s.lastDay)}.`;
}
