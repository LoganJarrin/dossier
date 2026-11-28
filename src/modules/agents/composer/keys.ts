/**
 * Composer keys → what they do: send (Enter or ⌘↵ per the setting),
 * start in the background (⌥⌘↵), queue for the next run instead of steering
 * the live one (⌘⇧↵), open the model picker (⌘⇧M), the effort picker
 * (⌘⇧E) or the base-branch picker (⌘⇧G, new tasks), cycle the permission
 * mode (⌘⇧A), and ↑/↓ prompt recall. Pure and import-free, so
 * `node --test` can run it.
 */

export type SendKey = "enter" | "modEnter";

export const SEND_KEYS: { id: SendKey; label: string }[] = [
  { id: "modEnter", label: "⌘↵ sends, ↵ adds a line" },
  { id: "enter", label: "↵ sends, ⇧↵ adds a line" },
];

/** A stored value that is not a known choice falls back to ⌘↵, the original behaviour. */
export function normaliseSendKey(v: unknown): SendKey {
  return v === "enter" ? "enter" : "modEnter";
}

export const sendHint = (k: SendKey) => (k === "enter" ? "↵" : "⌘↵");

export interface KeyLike {
  key: string;
  code?: string;
  metaKey: boolean;
  ctrlKey: boolean;
  shiftKey: boolean;
  altKey: boolean;
  /** An IME composition is in progress; its Enter confirms the text. */
  isComposing?: boolean;
}

/** The fields read here from a React keyboard event. */
export function keyOf(e: KeyLike & { keyCode: number; nativeEvent: { isComposing: boolean } }): KeyLike {
  // WebKit reports isComposing false on the Enter that confirms an IME composition; keyCode 229 still marks it.
  return { key: e.key, code: e.code, metaKey: e.metaKey, ctrlKey: e.ctrlKey, shiftKey: e.shiftKey, altKey: e.altKey, isComposing: e.nativeEvent.isComposing || e.keyCode === 229 };
}

export type ComposerAction = "send" | "background" | "queue" | "model" | "effort" | "mode" | "branch" | "recallUp" | "recallDown";

const letter = (e: KeyLike, l: string) => e.code === `Key${l.toUpperCase()}` || e.key.toLowerCase() === l;

export function composerAction(e: KeyLike, sendKey: SendKey): ComposerAction | null {
  if (e.isComposing) return null;
  const mod = e.metaKey || e.ctrlKey;
  if (e.key === "Enter") {
    if (mod && e.altKey) return "background";
    if (mod && e.shiftKey) return "queue";
    if (mod) return "send";
    return sendKey === "enter" && !e.shiftKey && !e.altKey ? "send" : null;
  }
  if (mod && e.shiftKey && !e.altKey) {
    if (letter(e, "m")) return "model";
    if (letter(e, "e")) return "effort";
    if (letter(e, "a")) return "mode";
    if (letter(e, "g")) return "branch";
    return null;
  }
  if (mod || e.altKey || e.shiftKey) return null;
  if (e.key === "ArrowUp") return "recallUp";
  if (e.key === "ArrowDown") return "recallDown";
  return null;
}

/** The entry after `current`, wrapping; the first when `current` is not in the list. */
export function cycle<T>(list: readonly T[], current: T): T {
  const i = list.indexOf(current);
  return list[(i + 1) % list.length];
}
