import { useQuery } from "@tanstack/react-query";
import { commands } from "@/lib/bindings";
import { moduleAction } from "@/lib/query";

// Types mirror src-tauri/src/modules/agents/schedules/model.rs (camelCase).
export type Schedule = Awaited<ReturnType<typeof commands.agentsSchedulesList>>[number];
export type ScheduleInput = Parameters<typeof commands.agentsScheduleSave>[0];
export type Target = Schedule["target"];

export const TARGETS: { id: Target; label: string }[] = [
  { id: "new_thread", label: "New thread each time" },
  { id: "continue", label: "One continuing thread" },
];

export const scheduleKeys = {
  all: ["agents", "schedules"] as const,
  list: ["agents", "schedules", "list"] as const,
};

export const scheduleApi = {
  list: () => commands.agentsSchedulesList(),
  save: (input: ScheduleInput) => commands.agentsScheduleSave(input),
  setEnabled: (id: number, enabled: boolean) => commands.agentsScheduleSetEnabled(id, enabled),
  remove: (id: number) => commands.agentsScheduleDelete(id),
  runNow: (id: number) => commands.agentsScheduleRunNow(id),
};

/** Refetched every minute so next run and last outcome stay current. */
export const useSchedules = () => useQuery({ queryKey: scheduleKeys.list, queryFn: scheduleApi.list, refetchInterval: 60_000 });

const useScheduleAction = moduleAction(scheduleKeys.all);

export const useSaveSchedule = () => useScheduleAction((input: ScheduleInput) => scheduleApi.save(input), "Scheduled prompt saved.");
export const useSetScheduleEnabled = () => useScheduleAction((p: { id: number; enabled: boolean }) => scheduleApi.setEnabled(p.id, p.enabled));
export const useDeleteSchedule = () => useScheduleAction((id: number) => scheduleApi.remove(id), "Scheduled prompt deleted.");
export const useRunScheduleNow = () => useScheduleAction((id: number) => scheduleApi.runNow(id));

/** A schedule as the editable input it came from. */
export function toInput(s: Schedule): ScheduleInput {
  return {
    id: s.id,
    name: s.name,
    repoId: s.repoId,
    prompt: s.prompt,
    spec: s.spec,
    target: s.target,
    model: s.model,
    permissionMode: s.permissionMode,
    effort: s.effort,
    enabled: s.enabled,
  };
}

/** A new, unsaved schedule. */
export function blankInput(repoId: number | null): ScheduleInput {
  return {
    id: null,
    name: "",
    repoId: repoId ?? 0,
    prompt: "",
    spec: { kind: "weekdays", at: 9 * 60 },
    target: "new_thread",
    model: "auto",
    permissionMode: "auto",
    effort: null,
    enabled: true,
  };
}
