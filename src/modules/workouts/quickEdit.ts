// Pure helpers for changing the routine from a workout card. No app imports,
// so `node --experimental-strip-types --test` can run the tests directly.

export type LoggedCell = { idx: number; weight: number | null; reps: number | null; skipped: boolean };

/** The fewest sets the routine can drop to without hiding a set logged today. */
export function minSetsKeepingLogged(entries: readonly LoggedCell[]): number {
  const logged = entries.filter((e) => e.weight !== null || e.reps !== null || e.skipped);
  return Math.max(1, ...logged.map((e) => e.idx + 1));
}

export const hasLoggedSets = (entries: readonly LoggedCell[]) =>
  entries.some((e) => e.weight !== null || e.reps !== null || e.skipped);

export type Scheme = { sets: number; repLow: number; repHigh: number; note: string };
export type SchemePatch = Partial<Scheme>;

export type SchemePlan =
  | { ok: true; patch: SchemePatch; undo: SchemePatch }
  | { ok: false; error: string };

const MAX_SETS = 20;
const MAX_REPS = 100;

/**
 * The patch from `prev` to the form's values (only fields that changed) and the
 * patch that puts them back. `minSets` keeps sets already logged today visible.
 */
export function planScheme(prev: Scheme, form: { sets: string; repLow: string; repHigh: string; note: string }, minSets: number): SchemePlan {
  const sets = Number(form.sets);
  const repLow = Number(form.repLow);
  const repHigh = Number(form.repHigh);
  if (![sets, repLow, repHigh].every(Number.isInteger)) return { ok: false, error: "Sets and reps are whole numbers." };
  if (sets < 1 || sets > MAX_SETS) return { ok: false, error: `Sets go from 1 to ${MAX_SETS}.` };
  if (sets < minSets) return { ok: false, error: `${minSets} sets are logged today, so keep at least ${minSets}.` };
  if (repLow < 0 || repHigh > MAX_REPS) return { ok: false, error: `Reps go from 0 to ${MAX_REPS}.` };
  if (repLow > repHigh) return { ok: false, error: "The low end of the rep range is above the high end." };
  const note = form.note.trim();
  if (note.length > 300) return { ok: false, error: "A note is limited to 300 characters." };
  const next: Scheme = { sets, repLow, repHigh, note };
  const patch: SchemePatch = {};
  const undo: SchemePatch = {};
  for (const k of ["sets", "repLow", "repHigh", "note"] as const) {
    if (next[k] !== prev[k]) {
      (patch as Record<string, unknown>)[k] = next[k];
      (undo as Record<string, unknown>)[k] = prev[k];
    }
  }
  return { ok: true, patch, undo };
}

/** A short "3×8–12" style description of a scheme change, for the toast. */
export function describeScheme(s: Pick<Scheme, "sets" | "repLow" | "repHigh">): string {
  const reps = s.repLow === s.repHigh ? `${s.repLow}` : `${s.repLow}–${s.repHigh}`;
  return `${s.sets}×${reps}`;
}

const norm = (s: string) => s.trim().replace(/\s+/g, " ").toLowerCase();

/**
 * Names to offer when swapping: the exercise's variants first, then names it
 * had in earlier program versions, then any extras (rotation pool lifts).
 * Blank names, duplicates (ignoring case and spacing) and the name already
 * shown on the card are dropped.
 */
export function swapSuggestions(a: {
  shown: string;
  variants: readonly string[];
  pastNames: readonly string[];
  extra?: readonly (string | null | undefined)[];
  limit?: number;
}): string[] {
  const seen = new Set([norm(a.shown)]);
  const out: string[] = [];
  for (const raw of [...a.variants, ...a.pastNames, ...(a.extra ?? [])]) {
    const name = raw?.trim();
    if (!name || seen.has(norm(name))) continue;
    seen.add(norm(name));
    out.push(name);
  }
  return out.slice(0, a.limit ?? 8);
}

type ProgramLike = { days: readonly { id: string; exercises: readonly { id: string; name: string }[] }[] };

/** Every name an exercise key had across program versions, newest first. */
export function pastNamesFor(programs: readonly (ProgramLike | undefined)[], dayId: string, exKey: string): string[] {
  const names: string[] = [];
  for (const p of [...programs].reverse()) {
    const ex = p?.days.find((d) => d.id === dayId)?.exercises.find((e) => e.id === exKey);
    if (ex && !names.includes(ex.name)) names.push(ex.name);
  }
  return names;
}

/** The key an atomic add returned; an add always returns one, so null means something went wrong. */
export function requireAddedKey(key: string | null | undefined): string {
  if (!key) throw new Error("The new exercise didn't show up in the program; check the Program tab.");
  return key;
}

type ExerciseLike = {
  name: string;
  sets: number;
  repLow: number;
  repHigh: number;
  mode: string;
  muscle: string | null;
  note: string | null;
  variants: readonly string[];
};

/** A patch that gives a new exercise all of `e`'s settings (an empty note clears it). */
export function fullPatch(e: ExerciseLike) {
  return {
    name: e.name,
    sets: e.sets,
    repLow: e.repLow,
    repHigh: e.repHigh,
    mode: e.mode,
    muscle: e.muscle,
    note: e.note ?? "",
    variants: [...e.variants],
  };
}

/**
 * Where to re-add a removed exercise so it lands back in its slot: after the
 * one before it, or, when it was first, after the new first one and then one
 * step up. `null` anchor means the day is now empty (add appends).
 */
export function reinsertPlan(keys: readonly string[], removedKey: string): { afterKey: string | null; moveUp: boolean } {
  const i = keys.indexOf(removedKey);
  if (i < 0) return { afterKey: keys.at(-1) ?? null, moveUp: false };
  if (i > 0) return { afterKey: keys[i - 1], moveUp: false };
  const rest = keys.filter((k) => k !== removedKey);
  if (rest.length === 0) return { afterKey: null, moveUp: false };
  return { afterKey: rest[0], moveUp: true };
}
