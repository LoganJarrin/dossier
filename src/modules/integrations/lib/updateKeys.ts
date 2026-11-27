/**
 * The `["integrations", …]` query keys an `integrations://updated` event of
 * `kind` can change. Kinds this does not know refresh the whole root.
 * Kinds come from `emit_updated` in src-tauri/src/modules/integrations.
 */
export function keysForUpdate(kind: string): string[][] {
  const k = (...rest: string[]) => ["integrations", ...rest];
  switch (kind) {
    // A sync also clears an account's error, which the accounts list shows.
    case "calendar":
    case "ics":
      return [k("calendars"), k("ics"), k("events"), k("accounts"), k("status")];
    case "mail":
      return [k("mail-inbox"), k("mail-config"), k("mail-resolve"), k("digest", "mail"), k("accounts"), k("status")];
    case "news":
      return [k("sources"), k("stories"), k("digest", "news"), k("research"), k("status")];
    case "appstore":
      return [k("appstore"), k("status")];
    default:
      return [["integrations"]];
  }
}
