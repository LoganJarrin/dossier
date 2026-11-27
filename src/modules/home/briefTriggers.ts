/** `integrations://updated` kinds that change the brief: calendar events, the mail digest, the news briefing, accounts. */
const BRIEF_KINDS = new Set(["calendar", "ics", "mail", "news", "accounts"]);

export const updateTouchesBrief = (kind: string) => BRIEF_KINDS.has(kind);

/**
 * Whether a successful mutation with this `mutationKey` changes the brief.
 * Study and Training writes have no backend event, and neither does the
 * brief's own setting (`SETTING_KEYS.homeBrief`); agents and integrations
 * writes reach the brief through their events instead.
 */
export function mutationTouchesBrief(key: readonly unknown[] | undefined): boolean {
  if (!key) return false;
  if (key[0] === "study" || key[0] === "workouts") return true;
  return key[0] === "settings" && key[1] === "home.brief";
}
