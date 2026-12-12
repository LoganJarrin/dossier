import { useEffect, useRef, useState } from "react";
import { Button } from "@/components/ui/button";
import { Textarea } from "@/components/ui/textarea";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { commands } from "@/lib/bindings";
import type { AskResult_Serialize, Change_Serialize, MatchOverride_Deserialize, Preview_Serialize, ProgramText } from "@/lib/bindings";
import { useDebounced } from "@/lib/hooks";
import { errorMessage, today } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { Pending } from "@/components/dossier/kit";
import { useWorkoutsMutation } from "../api";
import { Hint } from "../components/primitives";

type Override = MatchOverride_Deserialize;

const FORMAT_HELP =
  "Each day starts with a line like “## Mon: Push — chest day”, and each exercise sits on its own line, such as " +
  "“Bench press 3x6-8 [bw+] (chest) | variants: Smith press — pause the first rep”. The weekday, the [bw] or [bw+] " +
  "tag, the muscle, the variants and the note are all optional. A line without sets and reps keeps the ones it had.";

/** Lines a client override can correct: a guessed rename or a cross-day move keeps history that may not belong. */
function canTreatAsNew(c: Change_Serialize) {
  return c.line != null && c.key != null && (c.kind === "exercise_renamed" || (c.kind === "exercise_moved" && c.summary.includes(" from ")));
}

function lineStart(text: string, line: number) {
  let at = 0;
  for (let i = 1; i < line; i++) {
    const next = text.indexOf("\n", at);
    if (next < 0) return text.length;
    at = next + 1;
  }
  return at;
}

function ChangeRow({ change, removed, onOverride }: {
  change: Change_Serialize;
  removed: Change_Serialize[];
  onOverride: (o: Override) => void;
}) {
  const line = change.line;
  return (
    <li className="flex flex-wrap items-center gap-x-2 gap-y-1 py-1 text-[12.5px]">
      {line != null && <span className="font-mono text-[11px] text-faint">{line}</span>}
      <span className="flex-1">{change.summary}</span>
      {line != null && canTreatAsNew(change) && (
        <Button variant="ghost" size="xs" onClick={() => onOverride({ line, key: null })}>Treat as new</Button>
      )}
      {line != null && change.kind === "exercise_added" && removed.length > 0 && (
        <Select value="" onValueChange={(key) => onOverride({ line, key })}>
          <SelectTrigger size="sm" aria-label="Same lift as" className="h-6 text-[11.5px]">
            <SelectValue placeholder="Same lift as…" />
          </SelectTrigger>
          <SelectContent>
            {removed.map((r) => (
              <SelectItem key={r.key} value={r.key ?? ""} className="text-[12px]">{r.summary.replace(/^Remove /, "").replace(/;.*$/, "")}</SelectItem>
            ))}
          </SelectContent>
        </Select>
      )}
    </li>
  );
}

function PreviewPanel({ preview, overrides, onOverride, onUndo, onJump }: {
  preview: Preview_Serialize | null;
  overrides: Override[];
  onOverride: (o: Override) => void;
  onUndo: (line: number) => void;
  onJump: (line: number) => void;
}) {
  if (!preview) return <Hint>Checking…</Hint>;
  if (preview.errors.length > 0) {
    return (
      <ul className="space-y-1">
        {preview.errors.map((e) => (
          <li key={`${e.line}-${e.message}`}>
            <button type="button" onClick={() => onJump(e.line)} className="text-left text-[12.5px] text-destructive hover:underline">
              <span className="font-mono">Line {e.line}:</span> {e.message}
            </button>
          </li>
        ))}
      </ul>
    );
  }
  const removed = preview.changes.filter((c) => c.kind === "exercise_removed" && c.key != null);
  return (
    <div className="space-y-3">
      {preview.changes.length === 0 ? (
        <Hint>No changes yet.</Hint>
      ) : (
        <ul className="divide-y">
          {preview.changes.map((c, i) => (
            <ChangeRow key={`${c.kind}-${c.line ?? c.key ?? i}-${i}`} change={c} removed={removed} onOverride={onOverride} />
          ))}
        </ul>
      )}
      {overrides.length > 0 && (
        <div className="space-y-1">
          {overrides.map((o) => (
            <div key={o.line} className="flex items-center gap-2 text-[12px] text-muted-foreground">
              Line {o.line} is {o.key ? "linked by hand" : "treated as a new lift"}.
              <Button variant="link" size="xs" onClick={() => onUndo(o.line)}>Undo</Button>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}

/**
 * The whole program as editable text with a live preview; Save writes one new version from today.
 * `suggested` opens it on the model's revision (from "Change with words") instead of the current text,
 * saved against the program the request was made on.
 */
export function RoutineTextEditor({ onClose, onSaved, suggested }: {
  onClose: () => void;
  onSaved?: () => void;
  suggested?: AskResult_Serialize;
}) {
  const t = today();
  // Read once: a refetch would move the base and hide a change made elsewhere.
  const [base, setBase] = useState<ProgramText | null>(
    suggested ? { text: suggested.text, baseVersionId: suggested.baseVersionId } : null,
  );
  const [loadError, setLoadError] = useState<unknown>(null);
  const [text, setText] = useState(suggested?.text ?? "");
  const [overrides, setOverrides] = useState<Override[]>([]);
  const [preview, setPreview] = useState<Preview_Serialize | null>(suggested?.preview ?? null);
  const area = useRef<HTMLTextAreaElement>(null);
  const apply = useWorkoutsMutation(
    (a: { text: string; base: string; overrides: Override[] }) =>
      commands.workoutsProgramApplyText(t, a.text, a.base, a.overrides.length ? a.overrides : null),
    "Routine saved",
  );

  useEffect(() => {
    if (suggested) return;
    let live = true;
    commands.workoutsProgramText(t).then(
      (p) => {
        if (!live) return;
        setBase(p);
        setText(p.text);
      },
      (e) => live && setLoadError(e),
    );
    return () => {
      live = false;
    };
  }, [t, suggested]);

  const debounced = useDebounced(text, 300);
  useEffect(() => {
    if (!base) return;
    let live = true;
    commands.workoutsProgramPreview(t, debounced, overrides.length ? overrides : null).then(
      (p) => live && setPreview(p),
      (e) => live && setPreview({ changes: [], errors: [{ line: 1, message: errorMessage(e) }] }),
    );
    return () => {
      live = false;
    };
  }, [base, debounced, overrides, t]);

  if (!base) return <Pending className="px-1 py-6" error={loadError} />;

  const dirty = text !== base.text;
  const stale = debounced !== text;
  const canSave = !stale && !!preview && preview.errors.length === 0 && preview.changes.length > 0 && !apply.isPending;

  const edit = (v: string) => {
    setText(v);
    // Overrides point at line numbers, which an edit can shift.
    if (overrides.length) setOverrides([]);
  };
  const override = (o: Override) => setOverrides((cur) => [...cur.filter((x) => x.line !== o.line), o]);
  const undo = (line: number) => setOverrides((cur) => cur.filter((x) => x.line !== line));
  const jump = (line: number) => {
    const el = area.current;
    if (!el) return;
    const start = lineStart(text, line);
    const end = text.indexOf("\n", start);
    el.focus();
    el.setSelectionRange(start, end < 0 ? text.length : end);
  };
  const cancel = () => {
    if (!dirty || window.confirm("Discard your edits to the routine?")) onClose();
  };
  const save = () =>
    apply.mutate({ text, base: base.baseVersionId, overrides }, {
      onSuccess: () => {
        onSaved?.();
        onClose();
      },
    });

  return (
    <div className="space-y-3">
      <div className="flex items-center gap-2">
        <h2 className="text-[14px] font-medium">{suggested ? "Review the suggested change" : "Edit routine as text"}</h2>
        <span className="ml-auto flex gap-2">
          <Button size="sm" variant="outline" onClick={cancel}>Cancel</Button>
          <Button size="sm" disabled={!canSave} onClick={save}>{apply.isPending ? "Saving…" : "Save"}</Button>
        </span>
      </div>
      {suggested && (
        <Hint>
          Claude rewrote the routine from your request, and nothing is saved yet. Check what saving changes, edit the
          text if anything is off, then save, or cancel to drop it.
        </Hint>
      )}
      <Hint>{FORMAT_HELP}</Hint>
      <div className="grid gap-4 md:grid-cols-[minmax(0,1fr)_320px]">
        <Textarea
          ref={area}
          value={text}
          onChange={(e) => edit(e.target.value)}
          spellCheck={false}
          aria-label="Routine text"
          className={cn("h-[70vh] min-h-[420px] resize-none font-mono text-[12.5px] leading-5 [field-sizing:fixed] md:text-[12.5px]",
            preview?.errors.length ? "border-destructive/60" : undefined)}
        />
        <div className="space-y-2">
          <div className="text-[12px] font-medium text-muted-foreground">
            {preview?.errors.length ? "Fix these lines to save" : "What saving changes, from today on"}
          </div>
          <PreviewPanel preview={preview} overrides={overrides} onOverride={override} onUndo={undo} onJump={jump} />
          <Hint className="pt-2">
            Renamed and moved lifts keep their logged history. Past days keep the program they had.
          </Hint>
        </div>
      </div>
    </div>
  );
}
