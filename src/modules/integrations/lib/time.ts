import { today } from "@/lib/ipc";
import type { CalendarEvent } from "../api";

export const DAY_MS = 86_400_000;

export function startOfDay(d: Date): Date {
  return new Date(d.getFullYear(), d.getMonth(), d.getDate());
}

export function addDays(d: Date, n: number): Date {
  return new Date(d.getFullYear(), d.getMonth(), d.getDate() + n, d.getHours(), d.getMinutes());
}

/** Monday of the week containing `d`. */
export function startOfWeek(d: Date): Date {
  const s = startOfDay(d);
  const dow = (s.getDay() + 6) % 7;
  return addDays(s, -dow);
}

export const iso = (d: Date) => d.toISOString();

/** Does the event touch the local day starting at `day`? */
export function onDay(e: CalendarEvent, day: Date): boolean {
  if (e.allDay && e.startDay && e.endDay) {
    const key = today(day);
    return e.startDay <= key && key < e.endDay;
  }
  const s = new Date(e.startAt).getTime();
  const en = new Date(e.endAt).getTime();
  const ds = day.getTime();
  return s < ds + DAY_MS && en > ds;
}

export function fmtTime(d: Date | string): string {
  const v = typeof d === "string" ? new Date(d) : d;
  return v.toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" });
}

export function fmtRange(e: CalendarEvent): string {
  if (e.allDay) return "All day";
  return `${fmtTime(e.startAt)} – ${fmtTime(e.endAt)}`;
}

export function fmtDayLabel(d: Date, now = new Date()): string {
  const diff = Math.round((startOfDay(d).getTime() - startOfDay(now).getTime()) / DAY_MS);
  const date = d.toLocaleDateString(undefined, { weekday: "long", month: "short", day: "numeric" });
  if (diff === 0) return `Today · ${date}`;
  if (diff === 1) return `Tomorrow · ${date}`;
  return date;
}

/** "in 12 min", "in 2 h 5 min", "now", "ended". */
export function relativeStart(e: CalendarEvent, now = new Date()): string {
  const s = new Date(e.startAt).getTime();
  const en = new Date(e.endAt).getTime();
  const t = now.getTime();
  if (t >= en) return "ended";
  if (t >= s) return "now";
  const mins = Math.round((s - t) / 60_000);
  if (mins < 60) return `in ${mins} min`;
  const h = Math.floor(mins / 60);
  const m = mins % 60;
  if (h >= 24) return `in ${Math.round(h / 24)} d`;
  return m ? `in ${h} h ${m} min` : `in ${h} h`;
}

export type Placed = { event: CalendarEvent; top: number; height: number; lane: number; lanes: number };

/**
 * Lay out timed events of one day into side-by-side lanes. `top`/`height`
 * are minutes from local midnight, clamped to the day.
 */
export function layoutDay(events: CalendarEvent[], day: Date): Placed[] {
  const ds = day.getTime();
  const items = events
    .filter((e) => !e.allDay)
    .map((e) => {
      const s = Math.max(new Date(e.startAt).getTime(), ds);
      const en = Math.min(new Date(e.endAt).getTime(), ds + DAY_MS);
      return { event: e, top: (s - ds) / 60_000, end: (en - ds) / 60_000 };
    })
    .filter((x) => x.end > x.top)
    .sort((a, b) => a.top - b.top || b.end - a.end);

  const out: Placed[] = [];
  let group: { item: (typeof items)[number]; lane: number }[] = [];
  let groupEnd = -1;
  const flush = () => {
    const lanes = Math.max(1, ...group.map((g) => g.lane + 1));
    for (const g of group) {
      out.push({ event: g.item.event, top: g.item.top, height: Math.max(g.item.end - g.item.top, 15), lane: g.lane, lanes });
    }
    group = [];
  };
  for (const it of items) {
    if (it.top >= groupEnd && group.length) flush();
    const laneEnds: number[] = [];
    for (const g of group) laneEnds[g.lane] = Math.max(laneEnds[g.lane] ?? -1, g.item.end);
    let lane = laneEnds.findIndex((end) => end <= it.top);
    if (lane === -1) lane = laneEnds.length;
    group.push({ item: it, lane });
    groupEnd = Math.max(groupEnd, it.end);
  }
  if (group.length) flush();
  return out;
}
