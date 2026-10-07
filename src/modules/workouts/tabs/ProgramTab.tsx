import { useState } from "react";
import { ArrowDown, ArrowUp, FileText, Plus, Trash2, X } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import type { AskResult_Serialize } from "@/lib/bindings";
import { today } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { api, useProgram, useProgramVersions, useWorkoutsMutation } from "../api";
import { Hint, Section } from "../components/primitives";
import { DOW_NAMES, prettyDate } from "../format";
import type { Exercise, ExercisePatch, LoadMode, ProgramOp, WorkoutDay } from "../types";
import { Pending } from "@/components/dossier/kit";
import { AskRoutineBox, useAskRoutine } from "./AskRoutineBox";
import { RoutineTextEditor } from "./RoutineTextEditor";

const MODES: { value: LoadMode; label: string }[] = [
  { value: "weighted", label: "weighted" },
  { value: "bw", label: "bodyweight" },
  { value: "bw_plus", label: "bw + weight" },
];

function MiniSelect({ value, options, onChange, label }: {
  value: string;
  options: { value: string; label: string }[];
  onChange: (v: string) => void;
  label: string;
}) {
  return (
    <Select value={value} onValueChange={onChange}>
      <SelectTrigger size="sm" aria-label={label} className="h-7 text-[12px]">
        <SelectValue />
      </SelectTrigger>
      <SelectContent>
        {options.map((o) => (
          <SelectItem key={o.value} value={o.value} className="text-[12.5px]">{o.label}</SelectItem>
        ))}
      </SelectContent>
    </Select>
  );
}

/** Text/number field that commits on blur or Enter. */
function Field({ value, onCommit, className, numeric, placeholder }: {
  value: string | number;
  onCommit: (v: string) => void;
  className?: string;
  numeric?: boolean;
  placeholder?: string;
}) {
  return (
    <Input
      key={String(value)}
      defaultValue={value}
      placeholder={placeholder}
      inputMode={numeric ? "numeric" : undefined}
      onBlur={(e) => e.target.value !== String(value) && onCommit(e.target.value)}
      onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
      className={cn("h-7 text-[12.5px]", numeric && "w-12 text-center font-mono tabular", className)}
    />
  );
}

function ExerciseRow({ dayId, ex, first, last, muscles, run }: {
  dayId: string;
  ex: Exercise;
  first: boolean;
  last: boolean;
  muscles: string[];
  run: (op: ProgramOp) => void;
}) {
  const edit = (patch: ExercisePatch) => run({ op: "edit", dayId, exKey: ex.id, patch });
  const int = (v: string, min: number) => Math.max(min, Number.parseInt(v, 10) || min);
  return (
    <div className="space-y-1.5 border-b py-3 last:border-b-0">
      <div className="flex items-center gap-1.5">
        <Field value={ex.name} onCommit={(name) => edit({ name })} className="flex-1" />
        <MiniSelect label="Muscle" value={ex.muscle ?? "other"} onChange={(muscle) => edit({ muscle })}
          options={muscles.map((m) => ({ value: m, label: m }))} />
        <Button variant="ghost" size="icon-sm" aria-label="Remove" onClick={() => run({ op: "remove", dayId, exKey: ex.id })}>
          <X />
        </Button>
      </div>
      <div className="flex flex-wrap items-center gap-1.5 text-[11.5px] text-muted-foreground">
        sets <Field numeric value={ex.sets} onCommit={(v) => edit({ sets: int(v, 1) })} />
        reps <Field numeric value={ex.repLow} onCommit={(v) => edit({ repLow: int(v, 0) })} />–
        <Field numeric value={ex.repHigh} onCommit={(v) => edit({ repHigh: int(v, 0) })} />
        <MiniSelect label="Loading" value={ex.mode} options={MODES} onChange={(m) => edit({ mode: m as LoadMode })} />
        {ex.pattern && <span className="rounded border px-1.5 py-0.5 font-mono text-[10.5px]">{ex.pattern}</span>}
        <span className="ml-auto flex gap-0.5">
          <Button variant="ghost" size="icon-xs" disabled={first} aria-label="Move up" onClick={() => run({ op: "move", dayId, exKey: ex.id, dir: -1 })}><ArrowUp /></Button>
          <Button variant="ghost" size="icon-xs" disabled={last} aria-label="Move down" onClick={() => run({ op: "move", dayId, exKey: ex.id, dir: 1 })}><ArrowDown /></Button>
          <Button variant="ghost" size="icon-xs" aria-label="Add below" onClick={() => run({ op: "add", dayId, afterKey: ex.id })}><Plus /></Button>
        </span>
      </div>
      <div className="flex gap-1.5">
        <Field
          value={ex.variants.join(", ")}
          placeholder="Alternatives, comma-separated (e.g. Pec fly, Cable fly)"
          onCommit={(v) => edit({ variants: v.split(",").map((s) => s.trim()).filter(Boolean) })}
          className="flex-1"
        />
        <Field value={ex.note ?? ""} placeholder="Coaching note" onCommit={(note) => edit({ note })} className="flex-1" />
      </div>
    </div>
  );
}

/** Title, tag, weekday, order and removal of one day. */
function DayControls({ day, days, run }: {
  day: WorkoutDay;
  days: WorkoutDay[];
  run: (op: ProgramOp) => void;
}) {
  const i = days.findIndex((d) => d.id === day.id);
  const weekdays = DOW_NAMES.map((name, dow) => {
    const other = days.find((d) => d.dow === dow && d.id !== day.id);
    return { value: String(dow), label: other ? `${name} (swaps with ${other.title})` : name };
  });
  const remove = () => {
    if (window.confirm(`Remove ${day.title} from today on? Past logs and their history stay.`)) {
      run({ op: "remove_day", dayId: day.id });
    }
  };
  return (
    <div className="mb-2 flex flex-wrap items-center gap-2">
      <Field value={day.title} onCommit={(title) => run({ op: "edit_day", dayId: day.id, title })} className="max-w-[240px] font-medium" />
      <Field value={day.tag} placeholder="Tag" onCommit={(tag) => run({ op: "edit_day", dayId: day.id, tag })} className="max-w-[180px]" />
      <MiniSelect label="Weekday" value={String(day.dow)} options={weekdays}
        onChange={(v) => run({ op: "edit_day", dayId: day.id, dow: Number(v) })} />
      <span className="ml-auto flex gap-0.5">
        <Button variant="ghost" size="icon-sm" disabled={i <= 0} aria-label="Move day up" onClick={() => run({ op: "move_day", dayId: day.id, dir: -1 })}><ArrowUp /></Button>
        <Button variant="ghost" size="icon-sm" disabled={i === days.length - 1} aria-label="Move day down" onClick={() => run({ op: "move_day", dayId: day.id, dir: 1 })}><ArrowDown /></Button>
        <Button variant="ghost" size="icon-sm" disabled={days.length <= 1} aria-label="Remove day" onClick={remove}><Trash2 /></Button>
      </span>
    </div>
  );
}

export function ProgramTab() {
  const t = today();
  const { data, error } = useProgram(t);
  const versions = useProgramVersions();
  const run = useWorkoutsMutation(api.programEdit);
  const [sel, setSel] = useState<string | null>(null);
  const [asText, setAsText] = useState(false);
  const [request, setRequest] = useState("");
  const [suggested, setSuggested] = useState<AskResult_Serialize | null>(null);
  const ask = useAskRoutine(setSuggested);
  if (asText || suggested) {
    const close = () => {
      setAsText(false);
      setSuggested(null);
    };
    const saved = () => {
      if (suggested) setRequest("");
    };
    return <RoutineTextEditor suggested={suggested ?? undefined} onClose={close} onSaved={saved} />;
  }
  if (!data) return <Pending className="px-1 py-6" error={error} />;
  const day = data.days.find((d) => d.id === sel) ?? data.days[0];
  const addDay = () =>
    run.mutate({ op: "add_day", afterDayId: day?.id ?? null, title: "New day", tag: "" }, {
      onSuccess: (id) => id && setSel(id),
    });

  return (
    <div>
      <Section title="Change with words">
        <AskRoutineBox request={request} onRequest={setRequest} pending={ask.isPending} onAsk={(r) => ask.mutate(r)} />
      </Section>
      <div className="grid gap-6 md:grid-cols-[180px_1fr]">
        <nav className="flex flex-row flex-wrap gap-1 md:flex-col">
          {data.days.map((d) => (
            <button key={d.id} type="button" onClick={() => setSel(d.id)}
              className={cn("rounded-md px-2 py-1.5 text-left text-[12.5px] hover:bg-muted",
                d.id === day?.id && "bg-muted text-foreground")}>
              <span className="font-mono text-muted-foreground">{DOW_NAMES[d.dow]}</span> {d.title}
              <span className="ml-1 font-mono text-[11px] text-faint">{d.exercises.length}</span>
            </button>
          ))}
          <Button variant="ghost" size="sm" className="justify-start" disabled={data.days.length >= 7} onClick={addDay}>
            <Plus /> Add day
          </Button>
          <Button variant="ghost" size="sm" className="justify-start" disabled={ask.isPending} onClick={() => setAsText(true)}>
            <FileText /> Edit as text
          </Button>
        </nav>
        {day ? (
          <div>
            <DayControls day={day} days={data.days} run={(op) => run.mutate(op)} />
            {day.exercises.map((ex, i) => (
              <ExerciseRow key={ex.id} dayId={day.id} ex={ex} first={i === 0} last={i === day.exercises.length - 1}
                muscles={data.muscles} run={(op) => run.mutate(op)} />
            ))}
            <div className="mt-3 flex gap-2">
              <Button size="sm" onClick={() => run.mutate({ op: "add", dayId: day.id, afterKey: null })}>
                <Plus /> Add exercise
              </Button>
              <Button size="sm" variant="outline" onClick={() => run.mutate({ op: "reset_day", dayId: day.id })}>
                Reset day
              </Button>
            </div>
            <Hint className="mt-3">
              Changes apply to every {DOW_NAMES[day.dow]} from today forward, and past logs keep the program they had.
              Weighted lifts need kg and reps, bodyweight moves take reps only, and bw + weight takes an optional added
              load per set, like weighted pull-ups.
            </Hint>
            <Section title="Versions" className="mt-6">
              {versions.data?.map((v) => (
                <div key={v.from} className="flex justify-between py-1 font-mono text-[12px] tabular text-muted-foreground">
                  <span className={cn(v.from === data.from && "text-foreground")}>
                    {v.from === "2000-01-01" ? "original" : prettyDate(v.from)}
                  </span>
                  <span>{v.exercises} exercises · {v.sets} sets/week</span>
                </div>
              ))}
            </Section>
          </div>
        ) : (
          <Hint>No program days.</Hint>
        )}
      </div>
    </div>
  );
}
