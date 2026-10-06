import { to12h } from "@/lib/locale";
// Day arithmetic on YYYY-MM-DD strings, through Date.UTC so DST cannot shorten a week.

function parts(iso: string): [number, number, number] {
  const [y, m, d] = iso.split("-").map(Number);
  return [y, m, d];
}

export function shiftDays(iso: string, delta: number): string {
  const [y, m, d] = parts(iso);
  return new Date(Date.UTC(y, m - 1, d + delta)).toISOString().slice(0, 10);
}

export function mondayOf(iso: string): string {
  const [y, m, d] = parts(iso);
  const dow = new Date(Date.UTC(y, m - 1, d)).getUTCDay() || 7;
  return shiftDays(iso, 1 - dow);
}

export function shiftMonth(month: string, delta: number): string {
  const [y, m] = month.split("-").map(Number);
  return new Date(Date.UTC(y, m - 1 + delta, 1)).toISOString().slice(0, 7);
}

/** Six weeks starting on the Monday on or before the 1st. */
export function monthCells(month: string): string[] {
  const start = mondayOf(`${month}-01`);
  return Array.from({ length: 42 }, (_, i) => shiftDays(start, i));
}

const SHORT = new Intl.DateTimeFormat(undefined, { month: "short", day: "numeric", timeZone: "UTC" });
const LONG = new Intl.DateTimeFormat(undefined, { weekday: "long", month: "long", day: "numeric", timeZone: "UTC" });
const MONTH = new Intl.DateTimeFormat(undefined, { month: "long", year: "numeric", timeZone: "UTC" });
const WEEKDAY = new Intl.DateTimeFormat(undefined, { weekday: "short", timeZone: "UTC" });

const asDate = (iso: string) => {
  const [y, m, d] = parts(iso);
  return new Date(Date.UTC(y, m - 1, d));
};

/** `Mar 3` */
export const formatShort = (iso: string) => SHORT.format(asDate(iso));
/** `Monday, March 3` */
export const formatLong = (iso: string) => LONG.format(asDate(iso));
export const formatMonth = (month: string) => MONTH.format(asDate(`${month}-01`));
export const weekdayShort = (iso: string) => WEEKDAY.format(asDate(iso));

/** Stored "HH:MM" shown as US 12-hour time ("4:30 PM"). */
const trimTime = (t: string) => to12h(t);

export function formatRange(start: string, end: string): string {
  if (start === "") return "all day";
  return end === "" || end === start ? trimTime(start) : `${trimTime(start)}–${trimTime(end)}`;
}

/** "today", "in 3d", "2d ago" — a plain distance, never a judgement. */
export function relDays(n: number): string {
  if (n === 0) return "today";
  return n > 0 ? `in ${n}d` : `${-n}d ago`;
}

/** ISO week key `YYYY-Www` (Thursday rule). */
export function isoWeekKey(iso: string): string {
  const date = asDate(iso);
  const dow = date.getUTCDay() || 7;
  date.setUTCDate(date.getUTCDate() + 4 - dow);
  const year = date.getUTCFullYear();
  const week = Math.ceil(((date.getTime() - Date.UTC(year, 0, 1)) / 86_400_000 + 1) / 7);
  return `${year}-W${String(week).padStart(2, "0")}`;
}
