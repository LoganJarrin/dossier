/**
 * Diff settings, kept per viewer (the Review pane, a thread's diff sheet) in
 * localStorage. Storage can be unavailable; the defaults then apply. Pure
 * and import-free, so `node --test` can run it.
 */

export interface DiffSettings {
  layout: "unified" | "split";
  /** `git diff -w` on the server. */
  ignoreWhitespace: boolean;
  /** Files start collapsed. */
  collapsed: boolean;
}

export const DEFAULT_DIFF_SETTINGS: DiffSettings = { layout: "unified", ignoreWhitespace: false, collapsed: false };

const key = (viewer: string) => `dossier.agents.diff.${viewer}`;

/** Stored JSON → settings; anything missing or malformed falls back to the default. */
export function parseDiffSettings(raw: string | null): DiffSettings {
  let v: Record<string, unknown> = {};
  try {
    const parsed: unknown = raw ? JSON.parse(raw) : {};
    if (parsed && typeof parsed === "object" && !Array.isArray(parsed)) v = parsed as Record<string, unknown>;
  } catch {
    /* malformed: defaults */
  }
  return {
    layout: v.layout === "split" ? "split" : DEFAULT_DIFF_SETTINGS.layout,
    ignoreWhitespace: typeof v.ignoreWhitespace === "boolean" ? v.ignoreWhitespace : DEFAULT_DIFF_SETTINGS.ignoreWhitespace,
    collapsed: typeof v.collapsed === "boolean" ? v.collapsed : DEFAULT_DIFF_SETTINGS.collapsed,
  };
}

export function loadDiffSettings(viewer: string): DiffSettings {
  try {
    return parseDiffSettings(localStorage.getItem(key(viewer)));
  } catch {
    return DEFAULT_DIFF_SETTINGS;
  }
}

export function saveDiffSettings(viewer: string, s: DiffSettings) {
  try {
    localStorage.setItem(key(viewer), JSON.stringify(s));
  } catch {
    /* storage unavailable */
  }
}
