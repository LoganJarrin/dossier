import type { UnlistenFn } from "@tauri-apps/api/event";

/** A generated backend event (`events.*` in bindings.ts) that carries a `T`. */
export interface BackendEvent<T> {
  listen: (cb: (event: { payload: T }) => void) => Promise<UnlistenFn>;
}

/** What a generated event carries: `PayloadOf<typeof events.agentsThreadUpdated>`. */
export type PayloadOf<E> = E extends BackendEvent<infer T> ? T : never;

/** Error shape every Rust command throws (see src-tauri/src/core/error.rs). */
export type { AppError } from "./bindings";
import type { AppError } from "./bindings";

export function isAppError(e: unknown): e is AppError {
  return typeof e === "object" && e !== null && "code" in e && "message" in e;
}

export function errorMessage(e: unknown): string {
  if (isAppError(e)) return e.message;
  if (e instanceof Error) return e.message;
  return String(e);
}

/** Local calendar day as YYYY-MM-DD. The frontend owns "today". */
export function today(d = new Date()): string {
  const y = d.getFullYear();
  const m = String(d.getMonth() + 1).padStart(2, "0");
  const day = String(d.getDate()).padStart(2, "0");
  return `${y}-${m}-${day}`;
}
