import { useCallback, useEffect, useState } from "react";
import { readText, writeText } from "@/lib/stored";

/** Where a composer's draft is kept: one per thread, one for the new-thread composer. */
export const draftKey = (threadId: string | null) => (threadId ? `dossier.agents.draft.${threadId}` : "dossier.agents.draft.new");

type Listener = (value: string) => void;

/** Mounted composers by draft key, so text written from outside (a quote) reaches the box. */
const listeners = new Map<string, Set<Listener>>();

/**
 * Change a draft from outside its composer: `update` gets the stored text and
 * returns the new one, which is stored and shown in any composer using `key`.
 */
export function updateDraft(key: string, update: (draft: string) => string) {
  const next = update(readText(key));
  writeText(key, next);
  listeners.get(key)?.forEach((l) => l(next));
}

/**
 * A composer's text, restored from this device's draft on mount. `setDraft`
 * is what typing calls and is stored; `show` puts text in the box without
 * storing it (a recalled prompt is not a draft until it is edited). Text
 * written with `updateDraft` replaces what the box shows.
 */
export function useDraft(key: string) {
  const [text, setText] = useState(() => readText(key));
  const setDraft = useCallback((value: string) => {
    setText(value);
    writeText(key, value);
  }, [key]);
  useEffect(() => {
    const set = listeners.get(key) ?? new Set<Listener>();
    listeners.set(key, set);
    set.add(setText);
    return () => {
      set.delete(setText);
      if (set.size === 0) listeners.delete(key);
    };
  }, [key]);
  return { text, setDraft, show: setText };
}
