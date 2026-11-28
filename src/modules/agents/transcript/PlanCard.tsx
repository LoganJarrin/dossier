import { createContext, useCallback, useContext, useMemo, useRef, useState } from "react";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import { Hammer } from "lucide-react";
import { Button } from "@/components/ui/button";
import { errorMessage } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { api, type Item, type PermissionRequest, type Thread } from "../api";
import { keys, useAnswerPermission, useUpdateThread } from "../hooks";
import { useDefaultPermissionMode } from "../composer/settings";
import { IMPLEMENT_PROMPT, modeAfterPlan, planText, promptForPlan } from "./plan";
import { AssistantText } from "./TextBody";

/** What a plan card can do on its thread; given by the thread page. */
export interface PlanActions {
  mode: string;
  lastRunId: number | null;
  pending: readonly PermissionRequest[];
  busy: boolean;
  /**
   * Leave Plan mode for the default mode. With the ExitPlanMode prompt still
   * waiting, approve it (the run carries on with the plan); without one,
   * send "Implement the plan." as a follow-up.
   */
  implement: (request?: PermissionRequest) => void;
}

export const PlanActionsContext = createContext<PlanActions | null>(null);

/** A plain follow-up that never answers a waiting prompt (the composer's send would decline one). */
function useSendPlain(threadId: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (prompt: string) => api.threadSend(threadId, prompt),
    onSuccess: () => {
      qc.invalidateQueries({ queryKey: keys.thread(threadId) });
      qc.invalidateQueries({ queryKey: keys.queue });
    },
    onError: (e: unknown) => toast.error(errorMessage(e)),
  });
}

export function usePlanActions(thread: Thread | undefined, lastRunId: number | null, pending: readonly PermissionRequest[]): PlanActions {
  const threadId = thread?.id ?? "";
  const answer = useAnswerPermission(threadId);
  const update = useUpdateThread(threadId);
  const send = useSendPlain(threadId);
  const defaultMode = useDefaultPermissionMode();
  const [busy, setBusy] = useState(false);
  // Prompts already approved here, so a second click before the view refreshes does not answer twice.
  const answered = useRef(new Set<string>());
  const mode = thread?.permissionMode ?? "";

  const implement = useCallback(
    (request?: PermissionRequest) => {
      if (!threadId || busy || (request && answered.current.has(request.requestId))) return;
      setBusy(true);
      void (async () => {
        try {
          if (request) {
            answered.current.add(request.requestId);
            await answer.mutateAsync({ requestId: request.requestId, allow: true }).catch((e: unknown) => {
              answered.current.delete(request.requestId);
              throw e;
            });
          }
          if (mode === "plan") await update.mutateAsync({ mode: modeAfterPlan(defaultMode) });
          if (!request) await send.mutateAsync(IMPLEMENT_PROMPT);
        } catch {
          // Each mutation toasts its own error.
        } finally {
          setBusy(false);
        }
      })();
    },
    [threadId, busy, mode, defaultMode, answer, update, send],
  );

  return useMemo(() => ({ mode, lastRunId, pending, busy, implement }), [mode, lastRunId, pending, busy, implement]);
}

/** The plan text, drawn like assistant text, in a card. */
export function PlanBody({ plan }: { plan: string | null }) {
  return plan ? <AssistantText text={plan} /> : <p className="text-[12px] text-muted-foreground">Claude did not include the plan text.</p>;
}

/**
 * An ExitPlanMode call in the transcript. While its prompt waits, the card
 * below the transcript answers it, so this one only points there; once
 * nothing waits, the newest plan of the newest run offers "Implement plan"
 * while the thread is still in Plan mode.
 */
export function PlanCard({ item, runId, latest }: { item: Item; runId: number; latest: boolean }) {
  const actions = useContext(PlanActionsContext);
  const plan = useMemo(() => planText(item.inputJson), [item.inputJson]);
  const waiting = actions ? promptForPlan(actions.pending, runId, item.itemId) : undefined;
  const finished = item.resultBytes !== null && item.resultBytes !== undefined;
  const canImplement = !!actions && !waiting && latest && actions.mode === "plan" && actions.lastRunId === runId;
  return (
    <div className={cn("rounded-lg border bg-card/60 p-3", canImplement && "border-ring/40")}>
      <p className="micro-label mb-1.5">Plan</p>
      <PlanBody plan={plan} />
      <div className="mt-2 flex items-center gap-3">
        {canImplement && (
          <Button size="sm" onClick={() => actions?.implement()} disabled={actions?.busy}><Hammer />Implement plan</Button>
        )}
        {waiting && <p className="text-[11.5px] text-needs">Waiting for your answer below.</p>}
        {!waiting && finished && (
          <p className={cn("text-[11.5px]", item.isError ? "text-muted-foreground" : "text-done")}>{item.isError ? "Not approved" : "Approved"}</p>
        )}
      </div>
    </div>
  );
}
