import type { LoadMode } from "./types";

/** Parse a YYYY-MM-DD key as a local date at midnight. */
export function parseKey(key: string): Date {
  const [y, m, d] = key.split("-").map(Number);
  return new Date(y, m - 1, d);
}

export function dateKey(d: Date): string {
  const y = d.getFullYear();
  const m = String(d.getMonth() + 1).padStart(2, "0");
  const day = String(d.getDate()).padStart(2, "0");
  return `${y}-${m}-${day}`;
}

export function addDays(key: string, n: number): string {
  const d = parseKey(key);
  d.setDate(d.getDate() + n);
  return dateKey(d);
}

/** Monday on or before `key` (start of its training week). */
export function weekStart(key: string): string {
  const back = (parseKey(key).getDay() + 6) % 7;
  return addDays(key, -back);
}

const DOW = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/** "Thu 18 Jun" */
export function prettyDate(key: string): string {
  const d = parseKey(key);
  return `${DOW[d.getDay()]} ${d.getDate()} ${MONTHS[d.getMonth()]}`;
}

export function shortDate(key: string): string {
  const d = parseKey(key);
  return `${d.getDate()} ${MONTHS[d.getMonth()]}`;
}

/** "1 Sep 2026" */
export function longDate(key: string): string {
  const d = parseKey(key);
  return `${d.getDate()} ${MONTHS[d.getMonth()]} ${d.getFullYear()}`;
}

export const DOW_NAMES = DOW;

/** "60kg × 8", "+10kg × 8", "BW × 8", "12 reps" (progress describeSet). */
export function describeSet(mode: LoadMode, weight: number, reps: number): string {
  if (mode === "bw") return `${reps} reps`;
  if (mode === "bw_plus") return weight > 0 ? `+${weight}kg × ${reps}` : `BW × ${reps}`;
  return `${weight}kg × ${reps}`;
}

export function signed(n: number, digits = 2): string {
  return `${n >= 0 ? "+" : ""}${n.toFixed(digits)}`;
}

export function thousands(n: number): string {
  return Math.round(n).toLocaleString("en-US");
}

export function pct(x: number): number {
  return Math.round(Math.max(0, Math.min(1, x)) * 100);
}

/** Parse a numeric field; "" → null, invalid → undefined. */
export function parseNum(s: string): number | null | undefined {
  const t = s.trim().replace(",", ".");
  if (t === "") return null;
  const n = Number(t);
  return Number.isFinite(n) && n >= 0 ? n : undefined;
}
