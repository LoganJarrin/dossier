import { today } from "@/lib/ipc";

/** Parse a local `YYYY-MM-DD` day at local noon (safe across DST changes). */
export function parseDay(day: string): Date {
  const [y, m, d] = day.split("-").map(Number);
  return new Date(y, (m ?? 1) - 1, d ?? 1, 12);
}

export const isDay = (s: string | null | undefined): s is string =>
  !!s && /^\d{4}-\d{2}-\d{2}$/.test(s) && !Number.isNaN(parseDay(s).getTime());

/** Monday of the week holding `day`, as `YYYY-MM-DD`. */
export function mondayOf(day: string): string {
  const d = parseDay(day);
  const back = (d.getDay() + 6) % 7;
  d.setDate(d.getDate() - back);
  return today(d);
}

export const isSunday = (d = new Date()) => d.getDay() === 0;

/** "Oct 5 – 11" or "Sep 29 – Oct 5". */
export function weekLabel(start: string, end: string): string {
  const a = parseDay(start);
  const b = parseDay(end);
  const month = (d: Date) => d.toLocaleDateString(undefined, { month: "short" });
  const tail = a.getMonth() === b.getMonth() ? `${b.getDate()}` : `${month(b)} ${b.getDate()}`;
  return `${month(a)} ${a.getDate()} – ${tail}`;
}

/** "Mon 13" */
export function shortDay(day: string): string {
  const d = parseDay(day);
  return `${d.toLocaleDateString(undefined, { weekday: "short" })} ${d.getDate()}`;
}

/** Local day of an RFC 3339 instant, or the all-day start day. */
export function eventDay(startAt: string, startDay: string | null): string {
  return startDay ?? today(new Date(startAt));
}
