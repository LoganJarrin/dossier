import { useEffect, useMemo, useState, type KeyboardEvent } from "react";
import { useSlashCommands } from "../hooks";
import { BUILTIN_COMMANDS, filterSlash, insertCommand, slashQueryOf, type SlashEntry } from "./slash";

/** The thread composer's `/` menu: open while the text is a lone `/word`; Dossier's commands, then the repo's. */
export function useSlashMenu(threadId: string, text: string, onInsert: (value: string) => void) {
  const query = slashQueryOf(text);
  const [dismissedAt, setDismissedAt] = useState<string | null>(null);
  const open = query !== null && dismissedAt !== text;
  const repo = useSlashCommands(threadId, query !== null);
  const entries = useMemo(() => {
    const fromRepo: SlashEntry[] = (repo.data ?? []).map((c) => ({ name: c.name, description: c.description, kind: c.kind }));
    return filterSlash([...BUILTIN_COMMANDS, ...fromRepo], query ?? "");
  }, [repo.data, query]);
  const [active, setActive] = useState(0);
  useEffect(() => setActive(0), [query]);

  const pick = (e: SlashEntry) => onInsert(insertCommand(e));

  /** Handles a key while the menu is open; true when it used it. */
  const onKey = (e: KeyboardEvent<HTMLElement>): boolean => {
    if (!open) return false;
    const mod = e.metaKey || e.ctrlKey || e.altKey;
    if ((e.key === "ArrowDown" || e.key === "ArrowUp") && !mod && !e.shiftKey && entries.length > 0) {
      e.preventDefault();
      const step = e.key === "ArrowDown" ? 1 : -1;
      setActive((i) => (i + step + entries.length) % entries.length);
      return true;
    }
    const chosen = entries[active];
    // ↵ completes a partial name; on an exact name (or with ⌘) it falls through and sends.
    if (chosen && (e.key === "Tab" || (e.key === "Enter" && !mod && !e.shiftKey && chosen.name !== query))) {
      e.preventDefault();
      pick(chosen);
      return true;
    }
    if (e.key === "Escape") {
      e.preventDefault();
      setDismissedAt(text);
      return true;
    }
    return false;
  };

  return { open, entries, active, setActive, pick, onKey, loading: repo.isFetching };
}
