// Pure formatting for agent usage. No "@/" imports, so node:test can load it.

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;

/** 12_000_000 → "3 h 20 min", 2_700_000 → "45 min", 20_000 → "<1 min", 0 → "0 min". */
export function formatDuration(ms: number | null | undefined): string {
  if (ms === null || ms === undefined || !Number.isFinite(ms) || ms <= 0) return "0 min";
  const totalMin = Math.round(ms / MINUTE);
  if (totalMin < 1) return "<1 min";
  const h = Math.floor(totalMin / 60);
  const m = totalMin % 60;
  if (h === 0) return `${m} min`;
  return m === 0 ? `${h} h` : `${h} h ${m} min`;
}

/** 980 → "980", 12_400 → "12.4k", 3_250_000 → "3.3M". */
export function formatTokens(n: number | null | undefined): string {
  if (n === null || n === undefined || !Number.isFinite(n) || n <= 0) return "0";
  if (n < 1_000) return String(Math.round(n));
  if (n < 1_000_000) return `${trim(n / 1_000)}k`;
  if (n < 1_000_000_000) return `${trim(n / 1_000_000)}M`;
  return `${trim(n / 1_000_000_000)}B`;
}

function trim(x: number): string {
  return x >= 100 ? String(Math.round(x)) : x.toFixed(1).replace(/\.0$/, "");
}

/** "≈ $4.20" for the API-equivalent estimate, "–" when nothing was recorded. */
export function formatEstimate(usd: number | null | undefined): string {
  if (usd === null || usd === undefined || !Number.isFinite(usd)) return "–";
  if (usd > 0 && usd < 0.01) return "≈ <$0.01";
  return `≈ $${usd.toFixed(usd < 100 ? 2 : 0)}`;
}

export type Trend = "up" | "down" | "flat" | "new" | "none";

export interface Change {
  trend: Trend;
  /** "+25%", "−40%", "same", "new", or "" when there is nothing to compare. */
  label: string;
}

/** How `cur` compares with `prev`; `prev` null means the range has no previous window. */
export function change(cur: number, prev: number | null | undefined): Change {
  if (prev === null || prev === undefined) return { trend: "none", label: "" };
  if (prev <= 0) return cur > 0 ? { trend: "new", label: "new" } : { trend: "none", label: "" };
  const pct = Math.round(((cur - prev) / prev) * 100);
  if (pct === 0) return { trend: "flat", label: "same" };
  return pct > 0 ? { trend: "up", label: `+${pct}%` } : { trend: "down", label: `−${Math.abs(pct)}%` };
}

const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/** "2026-10-05", "2026-10-11" → "Oct 5 – 11, 2026"; across months/years it spells both out. */
export function dayRange(from: string | null, to: string | null): string {
  const a = parseDay(from);
  const b = parseDay(to);
  if (!a || !b) return "All time";
  if (a.y === b.y && a.m === b.m) return `${MONTHS[a.m]} ${a.d} – ${b.d}, ${b.y}`;
  if (a.y === b.y) return `${MONTHS[a.m]} ${a.d} – ${MONTHS[b.m]} ${b.d}, ${b.y}`;
  return `${MONTHS[a.m]} ${a.d}, ${a.y} – ${MONTHS[b.m]} ${b.d}, ${b.y}`;
}

function parseDay(s: string | null): { y: number; m: number; d: number } | null {
  const hit = s ? /^(\d{4})-(\d{2})-(\d{2})$/.exec(s) : null;
  if (!hit) return null;
  const m = Number(hit[2]) - 1;
  if (m < 0 || m > 11) return null;
  return { y: Number(hit[1]), m, d: Number(hit[3]) };
}

/** Milliseconds as hours for chart values (one decimal place). */
export function toHours(ms: number): number {
  return Math.round((ms / HOUR) * 10) / 10;
}
