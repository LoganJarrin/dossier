/**
 * Pure helpers for the App Store Connect settings and widget. No Tauri
 * imports, so the node test runner can load this file directly.
 */

export type Tone = "done" | "running" | "needs" | "failed" | "muted";

const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

/** A sentence when the Issuer ID is not a UUID, else null. */
export function issuerIdProblem(value: string): string | null {
  return UUID.test(value.trim())
    ? null
    : "The Issuer ID should be a UUID like 57246542-96fe-1a63-e053-0824d011072a.";
}

/** A sentence when the Key ID is not 10 letters and digits, else null. */
export function keyIdProblem(value: string): string | null {
  return /^[0-9a-z]{10}$/i.test(value.trim()) ? null : "The Key ID should be 10 letters and digits, like 2X9R4HXF34.";
}

/** A sentence when pasted text is not a PKCS#8 PEM, else null. The backend checks it again. */
export function pemProblem(value: string): string | null {
  const v = value.trim();
  return v.startsWith("-----BEGIN PRIVATE KEY-----") && v.endsWith("-----END PRIVATE KEY-----")
    ? null
    : "Paste the whole .p8 file, from -----BEGIN PRIVATE KEY----- to -----END PRIVATE KEY-----.";
}

/** "Oct 13, 4:05 PM" for an RFC 3339 instant; "today" and "yesterday" read better than dates. */
export function checkedLabel(iso: string | null | undefined, now: Date = new Date()): string | null {
  if (!iso) return null;
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return null;
  // Newer ICU puts a narrow no-break space before AM/PM; use a plain one.
  const time = d
    .toLocaleTimeString("en-US", { hour: "numeric", minute: "2-digit", hour12: true })
    .replace(/[  ]/g, " ");
  const day = (x: Date) => `${x.getFullYear()}-${x.getMonth()}-${x.getDate()}`;
  const yesterday = new Date(now);
  yesterday.setDate(now.getDate() - 1);
  if (day(d) === day(now)) return `today at ${time}`;
  if (day(d) === day(yesterday)) return `yesterday at ${time}`;
  const date = d.toLocaleDateString("en-US", { month: "short", day: "numeric" });
  return `${date} at ${time}`;
}

/** Tailwind classes for a state chip. */
export function toneClass(tone: Tone): string {
  switch (tone) {
    case "done":
      return "bg-done/15 text-done";
    case "running":
      return "bg-running/15 text-running";
    case "needs":
      return "bg-needs/15 text-needs";
    case "failed":
      return "bg-failed/15 text-failed";
    default:
      return "bg-muted text-muted-foreground";
  }
}
