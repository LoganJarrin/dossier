/**
 * Which list section a thread belongs in: Active, Snoozed (until its time)
 * or Settled. Mirrors settle.rs: a snooze in the past no longer hides the
 * thread even before the wake job clears it. Pure, so `node --test` can run it.
 */

export type Section = "active" | "snoozed" | "settled";

export interface LifecycleFields {
  settledAt: string | null;
  snoozedUntil: string | null;
  wokeAt: string | null;
}

export function sectionOf(t: LifecycleFields, now: Date): Section {
  if (t.snoozedUntil && Date.parse(t.snoozedUntil) > now.getTime()) return "snoozed";
  if (t.settledAt) return "settled";
  return "active";
}

/** Split a list (order kept) into its sections; snoozed threads soonest to wake first. */
export function splitSections<T extends LifecycleFields>(list: T[], now: Date): Record<Section, T[]> {
  const out: Record<Section, T[]> = { active: [], snoozed: [], settled: [] };
  for (const t of list) out[sectionOf(t, now)].push(t);
  out.snoozed.sort((a, b) => Date.parse(a.snoozedUntil ?? "") - Date.parse(b.snoozedUntil ?? ""));
  return out;
}

/** The thread came back from a snooze and the owner hasn't opened it yet. */
export const wokeUp = (t: LifecycleFields, now: Date) => !!t.wokeAt && sectionOf(t, now) === "active";
