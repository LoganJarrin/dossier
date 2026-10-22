import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import { errorMessage } from "@/lib/ipc";
import { commands } from "@/lib/bindings";
import { threadViewOnly } from "../hooks";

export type { HelpAction, HelpRequest, HelpStatus } from "./format";

// Commands live in src-tauri/src/modules/agents/help/commands.rs. A thread's
// own requests come with its view (useThreadView in ../hooks.ts).
export const helpApi = {
  pending: () => commands.agentsHelpList(),
  approve: (id: number) => commands.agentsHelpApprove(id),
  decline: (id: number, note?: string) => commands.agentsHelpDecline(id, note ?? null),
  answer: (id: number, text?: string) => commands.agentsHelpAnswer(id, text ?? null),
};

export const helpKeys = {
  all: ["agents", "help"] as const,
  pending: ["agents", "help", "pending"] as const,
};

export const usePendingHelp = () => useQuery({ queryKey: helpKeys.pending, queryFn: helpApi.pending });

/** Approve / decline / answer one of a thread's requests, refreshing the pending list and that thread's view afterwards. */
export function useHelpDecision(threadId: string) {
  const qc = useQueryClient();
  const settle = () => {
    qc.invalidateQueries({ queryKey: helpKeys.all });
    qc.invalidateQueries(threadViewOnly(threadId));
    qc.invalidateQueries({ queryKey: ["agents", "queue"] });
  };
  const onError = (e: unknown) => toast.error(errorMessage(e));
  const approve = useMutation({ mutationFn: (id: number) => helpApi.approve(id), onSettled: settle, onError });
  const decline = useMutation({ mutationFn: (a: { id: number; note?: string }) => helpApi.decline(a.id, a.note), onSettled: settle, onError });
  const answer = useMutation({ mutationFn: (a: { id: number; text?: string }) => helpApi.answer(a.id, a.text), onSettled: settle, onError });
  return { approve, decline, answer, busy: approve.isPending || decline.isPending || answer.isPending };
}
