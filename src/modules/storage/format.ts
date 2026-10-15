import type { Category, Disk } from "./api";
import { formatBytes } from "@/lib/format";

const GB = 1e9;

/** "1.2M", "48K" for file counts. */
export function formatCount(n: number): string {
  if (n >= 1e6) return `${(n / 1e6).toFixed(1)}M`;
  if (n >= 1e4) return `${Math.round(n / 1e3)}K`;
  return n.toLocaleString("en-US");
}

/** `/Users/o/Library/Caches` → `~/Library/Caches`. */
export function tilde(path: string, home: string): string {
  if (path === home) return "~";
  return path.startsWith(`${home}/`) ? `~${path.slice(home.length)}` : path;
}

/** "unused 3 months", "used 2 days ago", "used today". */
export function lastUsed(unixSeconds: number | null, now = Date.now()): string {
  if (unixSeconds == null) return "never used";
  const days = Math.floor((now / 1000 - unixSeconds) / 86_400);
  if (days < 1) return "used today";
  if (days < 14) return `used ${days} day${days === 1 ? "" : "s"} ago`;
  if (days < 60) return `unused ${Math.round(days / 7)} weeks`;
  if (days < 365) return `unused ${Math.round(days / 30)} months`;
  const years = Math.round(days / 365);
  return `unused ${years} year${years === 1 ? "" : "s"}`;
}

/** "Oct 15 at 4:30 PM" (US 12-hour). */
export function scannedAt(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return "";
  const day = d.toLocaleDateString("en-US", { month: "short", day: "numeric" });
  const time = d.toLocaleTimeString("en-US", { hour: "numeric", minute: "2-digit", hour12: true });
  return `${day} at ${time}`;
}

export const CATEGORY: Record<Category, { label: string; color: string }> = {
  documents: { label: "Documents & media", color: "var(--chart-4)" },
  code: { label: "Code projects", color: "var(--chart-3)" },
  devTools: { label: "Dev tools & other", color: "var(--faint)" },
  sdks: { label: "iOS & Android SDKs", color: "#22b8cf" },
  aiModels: { label: "AI models", color: "var(--chart-5)" },
  packageCaches: { label: "Package caches", color: "var(--chart-1)" },
  buildOutput: { label: "Build output", color: "#d4a72c" },
  dossier: { label: "Dossier", color: "var(--status-done)" },
};

export const CATEGORY_ORDER: Category[] = [
  "documents",
  "devTools",
  "code",
  "sdks",
  "aiModels",
  "packageCaches",
  "buildOutput",
  "dossier",
];

/** One plain sentence about how urgent cleaning up is. */
export function diskSentence(disk: Disk, safeBytes: number): string {
  const pct = Math.round((disk.used / Math.max(1, disk.total)) * 100);
  const free = formatBytes(disk.free);
  const safe = safeBytes > 0 ? ` The safe items alone would free ${formatBytes(safeBytes)}.` : "";
  if (disk.free < 10 * GB || disk.free / disk.total < 0.1) {
    return `Your disk is ${pct}% full with ${free} free. Clear the safe items now; macOS needs about 10–15 GB free to install updates and to swap memory.${safe}`;
  }
  if (disk.free / disk.total < 0.2) {
    return `Your disk is ${pct}% full with ${free} free. Clearing the safe items soon keeps updates and swap comfortable.${safe}`;
  }
  return `You have ${free} free, which is plenty. Clear caches when a tool feels stale or a project is finished rather than on a schedule.`;
}

export const isLow = (disk: Disk | null | undefined) => !!disk && (disk.free < 10 * GB || disk.free / disk.total < 0.1);
