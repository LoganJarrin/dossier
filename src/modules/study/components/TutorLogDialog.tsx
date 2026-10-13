import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Textarea } from "@/components/ui/textarea";
import { errorMessage } from "@/lib/ipc";
import { api, useStudyPlan, type TutorOutcome } from "../api";
import { useDebounced } from "@/lib/hooks";

const MAX_CHARS = 20_000;
const PREVIEW_DELAY_MS = 350;

/**
 * Paste the summary block a Claude tutor session ends with. A debounced
 * preview (nothing written) lists what "Log session" will do, in sentences.
 */
export function TutorLogDialog({
  day,
  open,
  onOpenChange,
}: {
  day: string;
  open: boolean;
  onOpenChange: (open: boolean) => void;
}) {
  const qc = useQueryClient();
  const [label, setLabel] = useState("");
  const [text, setText] = useState("");
  const settledText = useDebounced(text.trim(), PREVIEW_DELAY_MS);
  const settledLabel = useDebounced(label.trim(), PREVIEW_DELAY_MS);
  const tooLong = text.length > MAX_CHARS;
  const subjectLabel = settledLabel === "" ? null : settledLabel;
  const sections = (useStudyPlan().data?.courses ?? []).flatMap((c) => (c.tutorSection ? [`${c.tutorSection}: …`] : []));
  const placeholder = ["SAT: math 12 / rw 0", "MISSES: none", ...sections, "NEXT: …"].join("\n");

  const preview = useQuery({
    queryKey: ["study", "tutor-preview", day, subjectLabel, settledText],
    queryFn: () => api.tutorLog({ day, text: settledText, subjectLabel, apply: false }),
    enabled: open && settledText !== "" && !tooLong,
    placeholderData: (prev) => prev,
    retry: false,
  });

  const reset = () => {
    setLabel("");
    setText("");
  };

  const log = useMutation({
    mutationKey: ["study", "tutor-log"],
    mutationFn: () => api.tutorLog({ day, text: text.trim(), subjectLabel: label.trim() || null, apply: true }),
    onSuccess: (o: TutorOutcome) => {
      void qc.invalidateQueries({ queryKey: ["study"] });
      // The journal and retry to-dos land in daily notes.
      void qc.invalidateQueries({ queryKey: ["notes"] });
      toast.success(`Logged the ${o.subject} session.`);
      reset();
      onOpenChange(false);
    },
    onError: (e) => toast.error(errorMessage(e)),
  });

  const waiting = text.trim() !== settledText || preview.isFetching;
  const outcome = settledText === "" ? undefined : preview.data;
  const canLog = text.trim() !== "" && !tooLong && !waiting && !!outcome && !outcome.alreadyLogged && !log.isPending;

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="sm:max-w-xl">
        <DialogHeader>
          <DialogTitle>Log tutor session</DialogTitle>
          <DialogDescription>
            Paste the summary block from the end of a Claude tutor session. Nothing is written until you choose Log
            session, and the preview below says exactly what will change.
          </DialogDescription>
        </DialogHeader>

        <div className="space-y-1.5">
          <label htmlFor="tutor-subject" className="micro-label">
            Subject
          </label>
          <Input
            id="tutor-subject"
            value={label}
            maxLength={60}
            placeholder="optional, guessed from the text"
            onChange={(e) => setLabel(e.target.value)}
          />
        </div>

        <div className="space-y-1.5">
          <label htmlFor="tutor-text" className="micro-label">
            Summary
          </label>
          <Textarea
            id="tutor-text"
            value={text}
            autoFocus
            spellCheck={false}
            placeholder={placeholder}
            className="max-h-64 min-h-36 font-mono text-[12.5px] md:text-[12.5px]"
            onChange={(e) => setText(e.target.value)}
          />
          {tooLong && (
            <p className="text-[12px] text-needs">
              That is longer than 20,000 characters, so paste just the summary block from the end of the session.
            </p>
          )}
        </div>

        <TutorPreview outcome={outcome} error={preview.error} waiting={waiting && text.trim() !== ""} empty={text.trim() === ""} />

        <DialogFooter>
          <Button size="sm" variant="ghost" onClick={() => onOpenChange(false)}>
            Cancel
          </Button>
          <Button size="sm" disabled={!canLog} onClick={() => log.mutate()}>
            {log.isPending ? "Logging…" : "Log session"}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

function TutorPreview({
  outcome,
  error,
  waiting,
  empty,
}: {
  outcome: TutorOutcome | undefined;
  error: unknown;
  waiting: boolean;
  empty: boolean;
}) {
  return (
    <div className="space-y-1.5" aria-live="polite">
      <div className="flex items-baseline gap-2">
        <h3 className="micro-label">What this will write</h3>
        {waiting && <span className="text-[11.5px] text-muted-foreground">reading…</span>}
      </div>
      <div className="max-h-56 overflow-y-auto rounded-md border border-hairline bg-muted/40 px-3 py-2.5 text-[12.5px] leading-relaxed">
        {empty && <p className="text-muted-foreground">Paste a summary block to see what it will write.</p>}
        {!empty && error != null && <p className="text-needs">{errorMessage(error)}</p>}
        {!empty && outcome && (
          <>
            <ul className="space-y-1">
              {outcome.summary.map((s, i) => (
                <li key={i}>{s}</li>
              ))}
            </ul>
            {outcome.warnings.length > 0 && (
              <ul className="mt-2 space-y-1 border-t border-hairline pt-2 text-needs">
                {outcome.warnings.map((w, i) => (
                  <li key={i}>{w}</li>
                ))}
              </ul>
            )}
          </>
        )}
      </div>
    </div>
  );
}
