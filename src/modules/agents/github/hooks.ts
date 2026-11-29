import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "react-router";
import { toast } from "sonner";
import { SETTING_KEYS } from "@/lib/bindings";
import { errorMessage } from "@/lib/ipc";
import { useSetting } from "@/lib/settings";
import { normaliseModel, type Model, type PermissionMode, type Thread } from "../api";
import { useDefaultPermissionMode } from "../composer/settings";
import { keys } from "../hooks";
import { githubApi, type IssueStartInput, type PrStartInput } from "./api";

export const githubKeys = {
  issues: (repoId: number) => ["agents", "github", "issues", repoId] as const,
};

const onError = (e: unknown) => toast.error(errorMessage(e));

export const useIssues = (repoId: number) =>
  useQuery({ queryKey: githubKeys.issues(repoId), queryFn: () => githubApi.issues(repoId), enabled: repoId > 0, staleTime: 60_000, retry: 0 });

/** The model and permission mode a new thread in this repo gets, as in the home composer. */
export function useStartDefaults(repoId: number): { model: Model; permissionMode: PermissionMode } {
  const globalModel = useSetting<unknown>(SETTING_KEYS.agentsDefaultModel, "auto");
  const repoModels = useSetting<Record<string, unknown>>(SETTING_KEYS.agentsRepoModels, {});
  const permissionMode = useDefaultPermissionMode();
  return { model: normaliseModel(repoModels[String(repoId)] ?? globalModel), permissionMode };
}

/** After a start: refresh the lists and open the new thread. */
function useOpenStarted() {
  const qc = useQueryClient();
  const navigate = useNavigate();
  return (t: Thread) => {
    [["agents", "threads"], keys.queue, keys.worktrees].forEach((k) => qc.invalidateQueries({ queryKey: k }));
    navigate(`/agents/${t.id}`);
  };
}

export function useStartFromIssue() {
  const open = useOpenStarted();
  return useMutation({ mutationFn: (input: IssueStartInput) => githubApi.startFromIssue(input), onSuccess: open, onError });
}

export function useStartOnPr() {
  const open = useOpenStarted();
  return useMutation({ mutationFn: (input: PrStartInput) => githubApi.startOnPr(input), onSuccess: open, onError });
}
