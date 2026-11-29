// Pure helpers for scheduled prompts: US 12-hour times and schedule labels.
// No runtime imports, so node's test runner can load it directly.

/** Mirrors schedules::spec::ScheduleSpec (`at` is minutes after local midnight). */
export type Spec =
  | { kind: "daily" | "weekdays" | "mondays"; at: number }
  | { kind: "every_hours"; hours: number };

export type SpecKind = Spec["kind"];

export const SPEC_KINDS: { id: SpecKind; label: string }[] = [
  { id: "daily", label: "Every day" },
  { id: "weekdays", label: "Weekdays" },
  { id: "mondays", label: "Every Monday" },
  { id: "every_hours", label: "Every N hours" },
];

export const MAX_EVERY_HOURS = 24;

export interface Clock12 {
  /** 1–12 */
  hour: number;
  minute: number;
  pm: boolean;
}

/** Minutes after midnight → 12-hour clock (0 is 12:00 AM, 720 is 12:00 PM). */
export function to12h(at: number): Clock12 {
  const total = ((Math.trunc(at) % 1440) + 1440) % 1440;
  const h24 = Math.floor(total / 60);
  return { hour: h24 % 12 === 0 ? 12 : h24 % 12, minute: total % 60, pm: h24 >= 12 };
}

/** 12-hour clock → minutes after midnight. */
export function from12h({ hour, minute, pm }: Clock12): number {
  return ((hour % 12) + (pm ? 12 : 0)) * 60 + minute;
}

/** "9:05 AM" */
export function timeLabel(at: number): string {
  const { hour, minute, pm } = to12h(at);
  return `${hour}:${String(minute).padStart(2, "0")} ${pm ? "PM" : "AM"}`;
}

/** "Weekdays at 9:00 AM", "Every 6 hours". */
export function specLabel(spec: Spec): string {
  switch (spec.kind) {
    case "daily":
      return `Every day at ${timeLabel(spec.at)}`;
    case "weekdays":
      return `Weekdays at ${timeLabel(spec.at)}`;
    case "mondays":
      return `Every Monday at ${timeLabel(spec.at)}`;
    case "every_hours":
      return spec.hours === 1 ? "Every hour" : `Every ${spec.hours} hours`;
  }
}

/** The same schedule moved to another kind, keeping its time where it can. */
export function withKind(spec: Spec, kind: SpecKind): Spec {
  if (kind === "every_hours") return { kind, hours: spec.kind === "every_hours" ? spec.hours : 6 };
  return { kind, at: spec.kind === "every_hours" ? 9 * 60 : spec.at };
}

/** Problems the backend would also reject, said before saving. */
export function specProblem(spec: Spec): string | null {
  if (spec.kind === "every_hours") {
    return Number.isInteger(spec.hours) && spec.hours >= 1 && spec.hours <= MAX_EVERY_HOURS ? null : `Choose from 1 to ${MAX_EVERY_HOURS} hours.`;
  }
  return Number.isInteger(spec.at) && spec.at >= 0 && spec.at < 1440 ? null : "Choose a time of day.";
}

interface LocalParts {
  /** Days since the epoch of the local calendar date. */
  day: number;
  minutes: number;
  weekday: string;
  month: string;
  date: number;
}

function localParts(d: Date, timeZone?: string): LocalParts {
  const num = new Intl.DateTimeFormat("en-US", { timeZone, year: "numeric", month: "numeric", day: "numeric", hour: "numeric", minute: "numeric", hourCycle: "h23" });
  const names = new Intl.DateTimeFormat("en-US", { timeZone, weekday: "short", month: "short" });
  const p = Object.fromEntries(num.formatToParts(d).map((x) => [x.type, x.value]));
  const n = Object.fromEntries(names.formatToParts(d).map((x) => [x.type, x.value]));
  const [y, m, date] = [Number(p.year), Number(p.month), Number(p.day)];
  return {
    day: Math.round(Date.UTC(y, m - 1, date) / 86_400_000),
    minutes: (Number(p.hour) % 24) * 60 + Number(p.minute),
    weekday: n.weekday ?? "",
    month: n.month ?? "",
    date,
  };
}

/**
 * When a run is or was, in 12-hour local time: "Today at 9:00 AM",
 * "Tomorrow at 6:00 PM", "Yesterday at 9:00 AM", "Mon, Nov 30 at 9:00 AM".
 * `timeZone` defaults to the system zone (tests pin one).
 */
export function whenLabel(iso: string, now: Date = new Date(), timeZone?: string): string {
  const at = new Date(iso);
  if (Number.isNaN(at.getTime())) return "";
  const t = localParts(at, timeZone);
  const today = localParts(now, timeZone).day;
  const time = timeLabel(t.minutes);
  if (t.day === today) return `Today at ${time}`;
  if (t.day === today + 1) return `Tomorrow at ${time}`;
  if (t.day === today - 1) return `Yesterday at ${time}`;
  return `${t.weekday}, ${t.month} ${t.date} at ${time}`;
}

export type Outcome = "started" | "sent" | "waiting" | "skipped" | "failed";

export const OUTCOME_LABELS: Record<Outcome, string> = {
  started: "Started a new thread",
  sent: "Sent to the thread",
  waiting: "Waiting to send",
  skipped: "Skipped",
  failed: "Failed",
};

export function outcomeLabel(o: string | null | undefined): string {
  return o && o in OUTCOME_LABELS ? OUTCOME_LABELS[o as Outcome] : "";
}

/** Whether the outcome needs the owner's eye. */
export function outcomeTone(o: string | null | undefined): "ok" | "muted" | "bad" {
  if (o === "failed") return "bad";
  if (o === "waiting" || o === "skipped") return "muted";
  return "ok";
}
