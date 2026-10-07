import { useQuery } from "@tanstack/react-query";
import { today } from "@/lib/ipc";
import type {
  DietVersion,
  FoodEntry,
  HabitStatus,
  ProgramOp,
  TrainingProfile,
  TrainingSettings,
} from "./types";
import { moduleAction } from "@/lib/query";
import { commands } from "@/lib/bindings";

const K = "workouts";

/** Every mutation refreshes all Training queries (the dataset is small). */
export const useWorkoutsMutation = moduleAction([K]);

// ---- queries ---------------------------------------------------------------

export const useDay = (date: string) =>
  useQuery({
    queryKey: [K, "day", date],
    queryFn: () => commands.workoutsGetDay(date, today()),
  });

export const useOverview = () =>
  useQuery({ queryKey: [K, "overview", today()], queryFn: () => commands.workoutsOverview(today()) });

export const useProgram = (date: string) =>
  useQuery({ queryKey: [K, "program", date], queryFn: () => commands.workoutsProgramGet(date) });

export const useProgramVersions = () =>
  useQuery({ queryKey: [K, "versions"], queryFn: () => commands.workoutsProgramVersions() });

export const usePatternStatuses = (date: string) =>
  useQuery({
    queryKey: [K, "patterns", date],
    queryFn: () => commands.workoutsPatternStatuses(date),
  });

export const useDietVersions = () =>
  useQuery({ queryKey: [K, "diets"], queryFn: () => commands.workoutsDietVersions() });

export const useSavedFoods = () =>
  useQuery({ queryKey: [K, "saved-foods"], queryFn: () => commands.workoutsSavedFoods() });

export const useBodySummary = () =>
  useQuery({ queryKey: [K, "body", today()], queryFn: () => commands.workoutsBodySummary(today()) });

export const useStrength = (date: string) =>
  useQuery({ queryKey: [K, "strength", date], queryFn: () => commands.workoutsStrength(date) });

export const useExerciseHistory = (exerciseKey: string | null, date: string) =>
  useQuery({
    queryKey: [K, "exercise-history", exerciseKey, date],
    queryFn: () => commands.workoutsExerciseHistory(exerciseKey ?? "", date),
    enabled: !!exerciseKey,
  });

export const useWeekReview = (end: string, weeks = 12) =>
  useQuery({
    queryKey: [K, "week", end, weeks],
    queryFn: () => commands.workoutsWeekReview(end, weeks),
  });

export const useConsistency = (from: string, to: string) =>
  useQuery({
    queryKey: [K, "consistency", from, to],
    queryFn: () => commands.workoutsConsistency(from, to, today()),
  });

export const useGain = (weeks = 8) =>
  useQuery({
    queryKey: [K, "gain", today(), weeks],
    queryFn: () => commands.workoutsGainEstimate(today(), weeks),
  });

export const useHistoryDates = () =>
  useQuery({ queryKey: [K, "history"], queryFn: () => commands.workoutsHistoryDates() });

export const useTrainingSettings = () =>
  useQuery({ queryKey: [K, "settings"], queryFn: () => commands.workoutsSettingsGet() });

export const useTrainingProfile = () =>
  useQuery({
    queryKey: [K, "profile", today()],
    queryFn: () => commands.workoutsProfileGet(today()),
  });

export const useHabits = () => useQuery({ queryKey: [K, "habits"], queryFn: () => commands.workoutsHabits() });

export const useImportHistory = () =>
  useQuery({ queryKey: [K, "imports"], queryFn: () => commands.workoutsImportHistory() });

// ---- commands --------------------------------------------------------------

export const api = {
  logSet: (a: {
    date: string;
    exerciseKey: string;
    index: number;
    weight: number | null;
    reps: number | null;
    skipped: boolean;
  }) => commands.workoutsLogSet(a.date, a.exerciseKey, a.index, a.weight, a.reps, a.skipped),
  fillFromLast: (a: { date: string; exerciseKey: string; setCount: number }) =>
    commands.workoutsFillFromLast(a.date, a.exerciseKey, a.setCount),
  setSkip: (a: { date: string; exerciseKey: string; skipped: boolean }) => commands.workoutsSetExerciseSkip(a.date, a.exerciseKey, a.skipped),
  setNote: (a: { date: string; exerciseKey: string; note: string }) => commands.workoutsSetExerciseNote(a.date, a.exerciseKey, a.note),
  setVariant: (a: { date: string; exerciseKey: string; variant: string }) =>
    commands.workoutsSetExerciseVariant(a.date, a.exerciseKey, a.variant),
  swap: (a: { date: string; dayId: string; exerciseKey: string; scope: "day" | "future" | "reset"; name: string }) =>
    commands.workoutsSwapExercise(a.date, today(), a.dayId, a.exerciseKey, a.scope, a.name),
  setDayFlags: (a: { date: string; vacation?: boolean; notes?: string }) => commands.workoutsSetDayFlags(a.date, a.vacation ?? null, a.notes ?? null),
  setVacationRange: (a: { from: string; to: string; value: boolean }) => commands.workoutsSetVacationRange(a.from, a.to, a.value),
  setHabit: (a: { date: string; habitId: string; status: HabitStatus | null }) => commands.workoutsSetHabit(a.date, a.habitId, a.status),
  setMeal: (a: { date: string; mealKey: string; status: "eaten" | "skipped" | null }) =>
    commands.workoutsSetMeal(a.date, a.mealKey, a.status),
  setMealAlt: (a: { date: string; mealKey: string; alt: Omit<FoodEntry, "id"> | null }) =>
    commands.workoutsSetMealAlt(a.date, a.mealKey, a.alt),
  addFood: (a: { date: string; food: Omit<FoodEntry, "id">; save: boolean }) => commands.workoutsAddFood(a.date, a.food, a.save),
  removeFood: (id: string) => commands.workoutsRemoveFood(id),
  saveFood: (food: Omit<FoodEntry, "id">) => commands.workoutsSaveFood(food),
  deleteSavedFood: (id: string) => commands.workoutsDeleteSavedFood(id),
  upsertDiet: (version: DietVersion) => commands.workoutsUpsertDietVersion(version),
  deleteDiet: (from: string) => commands.workoutsDeleteDietVersion(from),
  setWeight: (a: { date: string; kg: number }) => commands.workoutsBodyweightSet(a.date, a.kg),
  deleteWeight: (date: string) => commands.workoutsBodyweightDelete(date),
  programEdit: (op: ProgramOp) => commands.workoutsProgramEdit(today(), op),
  rotate: (patternId: string) => commands.workoutsRotatePattern(today(), patternId),
  undoRotate: (patternId: string) => commands.workoutsRotateUndo(today(), patternId),
  /** Only the fields given are written, so two quick changes never overwrite each other. */
  patchSettings: (patch: Partial<TrainingSettings>) => commands.workoutsSettingsPatch(patch),
  saveProfile: (profile: TrainingProfile) => commands.workoutsProfileSet(profile),
  upsertHabit: (habit: { id: string | null; name: string; detail: string; schedule: string; archived: boolean }) =>
    commands.workoutsHabitUpsert(habit),
  importJson: (a: { path: string; mode: "replace" | "merge" }) => commands.workoutsImportProgressJson(a.path, a.mode),
  importNeon: (a: { databaseUrl: string; space: string; mode: "replace" | "merge" }) =>
    commands.workoutsImportProgressNeon(a.databaseUrl, a.space, a.mode),
  exportJson: (path: string) => commands.workoutsExportJson(path, today()),
  exportCsv: (a: { kind: "sets" | "bodyweight"; path: string }) => commands.workoutsExportCsv(a.kind, a.path),
};
