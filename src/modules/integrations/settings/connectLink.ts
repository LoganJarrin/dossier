/**
 * Pure helpers for "Sign in with another browser". No Tauri imports, so the
 * node test runner can load this file directly.
 */

/** Must match `CANCELLED` in src-tauri/src/modules/integrations/google/connect.rs. */
export const SIGN_IN_CANCELLED = "Google sign-in was cancelled.";

/** True for the error a cancelled Google sign-in rejects with; the UI stays quiet on it. */
export function isSignInCancelled(e: unknown): boolean {
  return (
    typeof e === "object" &&
    e !== null &&
    "message" in e &&
    (e as { message: unknown }).message === SIGN_IN_CANCELLED
  );
}

/** The address to pass as Google's login hint: trimmed and lowercased, or undefined when blank. */
export function normalizeLoginHint(value: string): string | undefined {
  const v = value.trim().toLowerCase();
  return v === "" ? undefined : v;
}

/** Loose email check matching the backend (`check_email`): something@something, at most 254 chars. */
export function isPlausibleEmail(value: string): boolean {
  const v = value.trim();
  return v.length > 0 && v.length <= 254 && /^[^\s@]+@[^\s@]+$/.test(v);
}

/** When a link shown at `shownAt` stops working, as a US 12-hour time ("4:35 PM"). */
export function linkExpiryLabel(shownAt: Date, expiresInSecs: number): string {
  const end = new Date(shownAt.getTime() + expiresInSecs * 1000);
  const h = end.getHours();
  const m = String(end.getMinutes()).padStart(2, "0");
  return `${h % 12 === 0 ? 12 : h % 12}:${m} ${h < 12 ? "AM" : "PM"}`;
}
