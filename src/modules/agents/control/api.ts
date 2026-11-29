import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import { commands } from "@/lib/bindings";
import { errorMessage } from "@/lib/ipc";

// Commands live in src-tauri/src/modules/agents/control/commands.rs.
export type ControlStatus = Awaited<ReturnType<typeof commands.agentsControlStatus>>;

export const controlApi = {
  status: () => commands.agentsControlStatus(),
  setEnabled: (enabled: boolean) => commands.agentsControlSetEnabled(enabled),
  rotate: () => commands.agentsControlRotateToken(),
  reveal: () => commands.agentsControlRevealToken(),
  installCli: () => commands.agentsControlInstallCli(),
};

export const controlKeys = { status: ["agents", "control", "status"] as const };

export const useControlStatus = () => useQuery({ queryKey: controlKeys.status, queryFn: controlApi.status });

/** The `claude mcp add` line for this listener. */
export function mcpAddCommand(port: number, token: string): string {
  return `claude mcp add --transport http dossier http://127.0.0.1:${port}/mcp --header "Authorization: Bearer ${token}"`;
}

/** Enable/disable, rotate and install, each refreshing the status from its answer. */
export function useControlActions() {
  const qc = useQueryClient();
  const onSuccess = (s: ControlStatus) => qc.setQueryData(controlKeys.status, s);
  const onError = (e: unknown) => {
    toast.error(errorMessage(e));
    qc.invalidateQueries({ queryKey: controlKeys.status });
  };
  const setEnabled = useMutation({ mutationFn: controlApi.setEnabled, onSuccess, onError });
  const rotate = useMutation({ mutationFn: controlApi.rotate, onSuccess, onError });
  const installCli = useMutation({ mutationFn: controlApi.installCli, onSuccess, onError });
  return { setEnabled, rotate, installCli, busy: setEnabled.isPending || rotate.isPending || installCli.isPending };
}
