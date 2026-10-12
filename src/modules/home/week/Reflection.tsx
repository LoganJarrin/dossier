import { useState } from "react";
import { Sparkles } from "lucide-react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Textarea } from "@/components/ui/textarea";
import { errorMessage } from "@/lib/ipc";
import { Cell, Quiet } from "../brief/parts";
import { useSaveReflection, useSummarize, type Reflection, type ReflectionInput } from "./api";

const PROMPTS: { key: keyof ReflectionInput; label: string; placeholder: string }[] = [
  { key: "wentWell", label: "What went well", placeholder: "Something that worked this week." },
  { key: "slipped", label: "What slipped", placeholder: "Something that did not happen as planned." },
  { key: "focus", label: "One focus for next week", placeholder: "The one thing to protect next week." },
];

const MAX_CHARS = 2000;

const fromReflection = (r: Reflection): ReflectionInput => ({ wentWell: r.wentWell, slipped: r.slipped, focus: r.focus });

function sameAnswers(a: ReflectionInput, b: ReflectionInput): boolean {
  return a.wentWell === b.wentWell && a.slipped === b.slipped && a.focus === b.focus;
}

/** Remount per week (key by week start) so the draft follows the week. */
export function ReflectionBox({ reflection }: { reflection: Reflection }) {
  const saved = fromReflection(reflection);
  const [draft, setDraft] = useState<ReflectionInput>(saved);
  const save = useSaveReflection(reflection.weekStart);
  const dirty = !sameAnswers(draft, saved);

  const submit = () => {
    const sent = draft;
    save.mutate(sent, {
      onSuccess: (r) => {
        // The backend trims answers; adopt its copy so the draft is clean,
        // unless more was typed while saving, which stays.
        setDraft((d) => (sameAnswers(d, sent) ? fromReflection(r) : d));
        toast.success("Reflection saved.");
      },
      onError: (e) => toast.error(`The reflection could not be saved: ${errorMessage(e)}`),
    });
  };

  return (
    <Cell label="Reflection" meta={reflection.updatedAt ? "saved" : undefined}>
      <div className="grid grid-cols-1 gap-3 md:grid-cols-3">
        {PROMPTS.map((p) => (
          <label key={p.key} className="space-y-1.5">
            <span className="micro-label">{p.label}</span>
            <Textarea
              value={draft[p.key]}
              maxLength={MAX_CHARS}
              placeholder={p.placeholder}
              onChange={(e) => setDraft({ ...draft, [p.key]: e.target.value })}
              onKeyDown={(e) => {
                if (e.key === "Enter" && (e.metaKey || e.ctrlKey) && dirty) submit();
              }}
              className="min-h-24 text-[13px]"
            />
          </label>
        ))}
      </div>
      <div className="mt-3 flex items-center gap-2">
        <Button size="sm" onClick={submit} disabled={!dirty || save.isPending}>
          {save.isPending ? "Saving…" : "Save"}
        </Button>
        {dirty && (
          <Button size="sm" variant="ghost" onClick={() => setDraft(saved)}>
            Discard
          </Button>
        )}
        <span className="ml-auto text-[11px] text-muted-foreground">Your answers stay on this computer.</span>
      </div>
      <Summary reflection={reflection} />
    </Cell>
  );
}

function Summary({ reflection }: { reflection: Reflection }) {
  const summarize = useSummarize(reflection.weekStart);
  const run = (refresh: boolean) =>
    summarize.mutate(refresh, {
      onError: (e) => toast.error(`The summary could not be written: ${errorMessage(e)}`),
    });
  const text = reflection.summary;
  return (
    <div className="mt-4 border-t border-hairline pt-3">
      <div className="flex items-center gap-2">
        <Sparkles className="size-3.5 text-muted-foreground" />
        <span className="micro-label">Summary</span>
        <Button
          size="xs"
          variant="ghost"
          className="ml-auto"
          disabled={summarize.isPending}
          onClick={() => run(text !== null)}
        >
          {summarize.isPending ? "Writing…" : text ? "Rewrite" : "Summarize"}
        </Button>
      </div>
      {summarize.isPending ? (
        <div className="mt-2 h-3 w-2/3 animate-pulse rounded bg-muted" />
      ) : text ? (
        <p className="mt-1.5 text-[13px] leading-relaxed text-foreground/90">{text}</p>
      ) : (
        <Quiet>
          A short, neutral summary can be written from this week's counts and titles. Your reflection answers are not
          sent.
        </Quiet>
      )}
    </div>
  );
}
