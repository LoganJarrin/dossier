import { create } from "zustand";

interface NotesUi {
  searchOpen: boolean;
  setSearchOpen: (open: boolean) => void;
  /** Tree rows the user expanded this session. */
  expanded: ReadonlySet<string>;
  setExpanded: (id: string, open: boolean) => void;
  expandMany: (ids: string[]) => void;
}

export const useNotesUi = create<NotesUi>((set) => ({
  searchOpen: false,
  setSearchOpen: (searchOpen) => set({ searchOpen }),
  expanded: new Set<string>(),
  setExpanded: (id, open) =>
    set((s) => {
      const next = new Set(s.expanded);
      if (open) next.add(id);
      else next.delete(id);
      return { expanded: next };
    }),
  expandMany: (ids) =>
    set((s) => (ids.every((i) => s.expanded.has(i)) ? s : { expanded: new Set([...s.expanded, ...ids]) })),
}));
