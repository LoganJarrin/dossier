/**
 * Study queries no integrations sync reaches: SAT practice, the build,
 * applications, reviews, content, tutor sessions, the timezone and the saved
 * school-calendar choice. Everything else (plan, agenda, courses, import
 * status, calendar and account lists) is built from synced data, and a new
 * key refreshes by default.
 */
const LOCAL_ONLY = new Set(["sat", "sat-summary", "build", "apps", "reviews", "content", "tutor-sessions", "tz", "school-calendar-choice"]);
/** Study queries that read the connected Google accounts (only an `accounts` update changes them). */
const ACCOUNT_FED = new Set(["google-accounts", "gcal"]);

/** Whether an `integrations://updated` of `kind` can change the study query `key`. */
export function studyKeyFedBy(kind: string, key: readonly unknown[]): boolean {
  if (key[0] !== "study") return false;
  const part = String(key[1]);
  if (LOCAL_ONLY.has(part)) return false;
  if (kind === "accounts") return true;
  if (kind === "calendar" || kind === "ics") return !ACCOUNT_FED.has(part);
  return false;
}
