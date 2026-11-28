/**
 * Context-window math for the thread details card. Pure and import-free, so
 * `node --test` can run it.
 */

export const DEFAULT_WINDOW = 200_000;
export const LONG_WINDOW = 1_000_000;

/** The model's context window: 1M when its id says so (`[1m]`, `-1m`, `1m-context`), otherwise 200k. */
export function contextWindow(model: string | null | undefined): number {
  return model && /(^|[^a-z0-9])1m([^a-z0-9]|$)/i.test(model) ? LONG_WINDOW : DEFAULT_WINDOW;
}

export interface UsageLike {
  model: string | null;
  inputTokens: number;
  cacheReadTokens: number;
  cacheCreationTokens: number;
}

export interface ContextUse {
  used: number;
  window: number;
  /** 0–100, rounded; may pass 100 when the window guess is too small. */
  percent: number;
}

/** What the model was last given (input plus cached input) against its window. */
export function contextUse(u: UsageLike | null | undefined, fallbackModel?: string | null): ContextUse | null {
  if (!u) return null;
  const used = Math.max(0, u.inputTokens) + Math.max(0, u.cacheReadTokens) + Math.max(0, u.cacheCreationTokens);
  const window = contextWindow(u.model ?? fallbackModel);
  return { used, window, percent: Math.round((used / window) * 100) };
}

/** Turns over the thread's runs; runs without a count add nothing. */
export function totalTurns(runs: readonly { numTurns: number | null }[]): number {
  return runs.reduce((s, r) => s + (r.numTurns ?? 0), 0);
}
