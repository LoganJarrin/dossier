import { useMutation } from "@tanstack/react-query";
import { Loader2 } from "lucide-react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Textarea } from "@/components/ui/textarea";
import { commands } from "@/lib/bindings";
import type { AskResult_Serialize } from "@/lib/bindings";
import { errorMessage, today } from "@/lib/ipc";
import { Hint } from "../components/primitives";

/**
 * Asks the model to rewrite the routine. An answer that changes nothing (the
 * request was unclear) only toasts; one with changes or line errors goes to
 * `onAnswer` for review. Held by the Program tab, so it outlives the box.
 */
export function useAskRoutine(onAnswer: (a: AskResult_Serialize) => void) {
  return useMutation({
    mutationFn: (request: string) => commands.workoutsProgramAsk(today(), request),
    onSuccess: (a) => {
      if (a.preview.errors.length === 0 && a.preview.changes.length === 0) {
        toast("Claude left the routine as it was. Try saying exactly what to change.");
      } else {
        onAnswer(a);
      }
    },
    onError: (e) => toast.error(errorMessage(e)),
  });
}

/** The backend refuses longer requests (workouts program/ask.rs). */
const MAX_REQUEST = 1000;

/**
 * "Change with words": the request box. Nothing is saved from here; the
 * request lives in the parent so it survives a cancelled review.
 */
export function AskRoutineBox({ request, onRequest, pending, onAsk }: {
  request: string;
  onRequest: (r: string) => void;
  pending: boolean;
  onAsk: (request: string) => void;
}) {
  const trimmed = request.trim();
  const submit = () => {
    if (trimmed && !pending) onAsk(trimmed);
  };

  return (
    <form
      className="space-y-2"
      onSubmit={(e) => {
        e.preventDefault();
        submit();
      }}
    >
      <Textarea
        value={request}
        onChange={(e) => onRequest(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) {
            e.preventDefault();
            submit();
          }
        }}
        maxLength={MAX_REQUEST}
        rows={2}
        disabled={pending}
        aria-label="Change the routine with words"
        placeholder="e.g. swap bench for incline DB press, make leg day 4×8–10, add face pulls to Pull"
        className="min-h-[60px] text-[12.5px] md:text-[12.5px]"
      />
      <div className="flex items-center gap-3">
        <Button type="submit" size="sm" disabled={!trimmed || pending}>
          {pending && <Loader2 className="animate-spin" />}
          {pending ? "Rewriting the routine…" : "Change with words"}
        </Button>
        <Hint className="flex-1">
          Claude rewrites your routine from the request, and you review every change before anything is saved. It
          takes a few seconds and uses a little of your Claude usage.
        </Hint>
      </div>
    </form>
  );
}
