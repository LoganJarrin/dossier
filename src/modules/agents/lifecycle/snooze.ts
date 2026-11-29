/**
 * Snooze presets and wake-time labels. Every function takes `now` and an
 * IANA time zone, so the presets land on the owner's wall clock (8 PM
 * tonight is 8 PM where they are, across DST changes) and the tests can pin
 * both. Labels are US 12-hour and built here, not by Intl, so they read the
 * same everywhere. Pure and import-free, so `node --test` can run it.
 */

export type PresetId = "hour" | "tonight" | "tomorrow" | "monday";

export interface SnoozePreset {
  id: PresetId;
  label: string;
  /** When it wakes, for the menu's right-hand side ("8:00 PM", "Mon, Dec 7 8:00 AM"). */
  detail: string;
  until: Date;
}

/** A wall-clock time in some zone. `month` is 1–12, `weekday` 0 (Sunday)–6. */
export interface Wall {
  year: number;
  month: number;
  day: number;
  hour: number;
  minute: number;
  weekday: number;
}

const WEEKDAYS = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const EVENING_HOUR = 20;
const MORNING_HOUR = 8;
const HOUR_MS = 3_600_000;

/** The owner's time zone, from the system. */
export function localTimeZone(): string {
  return Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC";
}

/** `d` on the wall clock of `timeZone`. */
export function wallTime(d: Date, timeZone: string): Wall {
  const parts = new Intl.DateTimeFormat("en-US", {
    timeZone,
    hourCycle: "h23",
    year: "numeric",
    month: "numeric",
    day: "numeric",
    hour: "numeric",
    minute: "numeric",
    weekday: "short",
  }).formatToParts(d);
  const get = (t: string) => parts.find((p) => p.type === t)?.value ?? "";
  return {
    year: Number(get("year")),
    month: Number(get("month")),
    day: Number(get("day")),
    hour: Number(get("hour")) % 24,
    minute: Number(get("minute")),
    weekday: WEEKDAYS.indexOf(get("weekday")),
  };
}

/** How far `timeZone`'s wall clock is ahead of UTC at `d`, in ms. */
function offsetMs(d: Date, timeZone: string): number {
  const w = wallTime(d, timeZone);
  const asUtc = Date.UTC(w.year, w.month - 1, w.day, w.hour, w.minute);
  return asUtc - Math.floor(d.getTime() / 60_000) * 60_000;
}

/** The instant a wall-clock time in `timeZone` falls on. */
export function fromWall(w: Pick<Wall, "year" | "month" | "day" | "hour" | "minute">, timeZone: string): Date {
  const utc = Date.UTC(w.year, w.month - 1, w.day, w.hour, w.minute);
  const first = offsetMs(new Date(utc), timeZone);
  let t = utc - first;
  // Across a DST change the offset at the answer can differ from the guess's.
  const second = offsetMs(new Date(t), timeZone);
  if (second !== first) t = utc - second;
  return new Date(t);
}

/** The calendar date `n` days after `w` (DST-free arithmetic on the date alone). */
function addDays(w: Wall, n: number): Pick<Wall, "year" | "month" | "day" | "weekday"> {
  const d = new Date(Date.UTC(w.year, w.month - 1, w.day + n));
  return { year: d.getUTCFullYear(), month: d.getUTCMonth() + 1, day: d.getUTCDate(), weekday: d.getUTCDay() };
}

/** "8:00 PM". */
export function clockLabel(w: Pick<Wall, "hour" | "minute">): string {
  const h12 = w.hour % 12 === 0 ? 12 : w.hour % 12;
  return `${h12}:${String(w.minute).padStart(2, "0")} ${w.hour < 12 ? "AM" : "PM"}`;
}

/**
 * When `until` is, relative to `now`: "8:00 PM" today, "Tomorrow 8:00 AM",
 * "Mon 8:00 AM" within the week, else "Dec 7, 8:00 AM" (with the year when it differs).
 */
export function wakeLabel(until: Date, now: Date, timeZone: string): string {
  const u = wallTime(until, timeZone);
  const n = wallTime(now, timeZone);
  const days = Math.round((Date.UTC(u.year, u.month - 1, u.day) - Date.UTC(n.year, n.month - 1, n.day)) / 86_400_000);
  const clock = clockLabel(u);
  if (days === 0) return clock;
  if (days === 1) return `Tomorrow ${clock}`;
  if (days > 1 && days < 7) return `${WEEKDAYS[u.weekday]} ${clock}`;
  const date = `${MONTHS[u.month - 1]} ${u.day}${u.year !== n.year ? `, ${u.year}` : ""}`;
  return `${date}, ${clock}`;
}

/**
 * The menu's presets at `now`: in 1 hour; tonight at 8 PM (only before
 * 8 PM); tomorrow at 8 AM; next Monday at 8 AM (the Monday after today, so
 * a week ahead on a Monday; left out on a Sunday, where it is tomorrow).
 */
export function snoozePresets(now: Date, timeZone: string): SnoozePreset[] {
  const w = wallTime(now, timeZone);
  const at = (date: Pick<Wall, "year" | "month" | "day">, hour: number) => fromWall({ ...date, hour, minute: 0 }, timeZone);
  const out: SnoozePreset[] = [];
  const hour = new Date(now.getTime() + HOUR_MS);
  out.push({ id: "hour", label: "In 1 hour", detail: clockLabel(wallTime(hour, timeZone)), until: hour });
  if (w.hour < EVENING_HOUR) {
    const tonight = at(w, EVENING_HOUR);
    out.push({ id: "tonight", label: "Tonight", detail: clockLabel(wallTime(tonight, timeZone)), until: tonight });
  }
  const tomorrowDate = addDays(w, 1);
  const tomorrow = at(tomorrowDate, MORNING_HOUR);
  out.push({ id: "tomorrow", label: "Tomorrow", detail: `${WEEKDAYS[tomorrowDate.weekday]} ${clockLabel({ hour: MORNING_HOUR, minute: 0 })}`, until: tomorrow });
  const toMonday = ((8 - w.weekday) % 7) || 7;
  if (toMonday !== 1) {
    const mondayDate = addDays(w, toMonday);
    out.push({
      id: "monday",
      label: "Next Monday",
      detail: `Mon, ${MONTHS[mondayDate.month - 1]} ${mondayDate.day} ${clockLabel({ hour: MORNING_HOUR, minute: 0 })}`,
      until: at(mondayDate, MORNING_HOUR),
    });
  }
  return out;
}

/**
 * A custom time from a `datetime-local` input ("2026-12-01T09:30") read on
 * `timeZone`'s wall clock; null when it is malformed or not in the future.
 */
export function parseCustom(value: string, now: Date, timeZone: string): Date | null {
  const m = /^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2})/.exec(value.trim());
  if (!m) return null;
  const [year, month, day, hour, minute] = m.slice(1).map(Number);
  if (month < 1 || month > 12 || day < 1 || day > 31 || hour > 23 || minute > 59) return null;
  const d = fromWall({ year, month, day, hour, minute }, timeZone);
  if (Number.isNaN(d.getTime()) || d.getTime() <= now.getTime()) return null;
  return d;
}

/** A `datetime-local` value for `d` on `timeZone`'s wall clock (the custom picker's starting value). */
export function toLocalInput(d: Date, timeZone: string): string {
  const w = wallTime(d, timeZone);
  const p = (n: number) => String(n).padStart(2, "0");
  return `${w.year}-${p(w.month)}-${p(w.day)}T${p(w.hour)}:${p(w.minute)}`;
}
