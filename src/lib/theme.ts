import { create } from "zustand";
import { readChoice, writeChoice } from "./stored";

export type ThemeMode = "system" | "dark" | "light";
const KEY = "dossier.theme";

function apply(mode: ThemeMode) {
  const dark =
    mode === "dark" ||
    (mode === "system" && window.matchMedia("(prefers-color-scheme: dark)").matches);
  document.documentElement.classList.toggle("dark", dark);
}

type ThemeState = { mode: ThemeMode; setMode: (m: ThemeMode) => void };

export const useTheme = create<ThemeState>((set) => ({
  mode: readChoice(KEY, ["system", "dark", "light"], "system"),
  setMode: (mode) => {
    writeChoice(KEY, mode);
    apply(mode);
    set({ mode });
  },
}));

export function initTheme() {
  apply(useTheme.getState().mode);
  window
    .matchMedia("(prefers-color-scheme: dark)")
    .addEventListener("change", () => apply(useTheme.getState().mode));
}
