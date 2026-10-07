import { create } from "zustand";
import { today } from "@/lib/ipc";
import { addDays } from "./format";

interface TrainingUi {
  /** working date shared by every tab */
  date: string;
  /** the local day when `date` was last synced, for auto-rolling at midnight */
  lastToday: string;
  setDate: (d: string) => void;
  step: (n: number) => void;
  goToday: () => void;
  /** roll forward when the local day changes while the user is on "today" */
  roll: () => void;
  rest: { endsAt: number; label: string; seconds: number } | null;
  startRest: (label: string, seconds: number) => void;
  stopRest: () => void;
}

export const useTraining = create<TrainingUi>((set, get) => ({
  date: today(),
  lastToday: today(),
  setDate: (date) => set({ date }),
  step: (n) => set({ date: addDays(get().date, n) }),
  goToday: () => set({ date: today(), lastToday: today() }),
  roll: () => {
    const now = today();
    const { date, lastToday } = get();
    if (now === lastToday) return;
    set({ lastToday: now, date: date === lastToday ? now : date });
  },
  rest: null,
  startRest: (label, seconds) =>
    set({ rest: seconds > 0 ? { endsAt: Date.now() + seconds * 1000, label, seconds } : null }),
  stopRest: () => set({ rest: null }),
}));
