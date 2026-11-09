import { create } from "zustand";
import { readChoice, writeChoice } from "@/lib/stored";
import { phaseFor, type Phase } from "./dither-scene";

/** Which sky the Home lighthouse shows, independent of the app theme. */
export type HeroScene = "time" | "theme" | "night" | "day";
export const HERO_SCENES: { id: HeroScene; label: string }[] = [
  { id: "time", label: "Time of day" },
  { id: "theme", label: "Match theme" },
  { id: "night", label: "Always night" },
  { id: "day", label: "Always day" },
];
const KEY = "dossier.heroScene";

export function scenePhase(scene: HeroScene, now = new Date()): Phase {
  switch (scene) {
    case "night":
      return "night";
    case "day":
      return "day";
    case "theme":
      return document.documentElement.classList.contains("dark") ? "night" : "day";
    default:
      return phaseFor(now);
  }
}

type State = { scene: HeroScene; setScene: (s: HeroScene) => void };

export const useHeroScene = create<State>((set) => ({
  scene: readChoice(KEY, HERO_SCENES.map((s) => s.id), "time"),
  setScene: (scene) => {
    writeChoice(KEY, scene);
    set({ scene });
  },
}));
