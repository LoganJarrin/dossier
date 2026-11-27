/**
 * Training queries no set reaches, by their second key part: the program
 * and its versions, diets, saved foods, body weight, settings, habits and
 * imports. Every other Training query (every date's day view, since a set
 * feeds later days' placeholders, and all stats) refreshes after a set
 * write, and a new key refreshes by default.
 */
const SET_FREE = new Set(["program", "versions", "diets", "saved-foods", "body", "settings", "habits", "imports"]);

/** Whether writing a set can change the query `key`. */
export function setWriteTouches(key: readonly unknown[]): boolean {
  return key[0] === "workouts" && !SET_FREE.has(String(key[1]));
}
