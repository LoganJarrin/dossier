import { useState, type ReactNode } from "react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { Textarea } from "@/components/ui/textarea";
import { EFFORTS, MODELS, PERMISSION_MODES, normaliseEffort, normaliseModel, type Repo } from "../api";
import { RepoPicker } from "../mailAuto/RepoPicker";
import { TARGETS, useSaveSchedule, type ScheduleInput, type Target } from "./api";
import { specProblem } from "./labels";
import { SpecPicker } from "./SpecPicker";

function Field({ label, children, hint }: { label: string; children: ReactNode; hint?: string }) {
  return (
    <div className="block text-[12.5px]">
      <span className="micro-label mb-1 block">{label}</span>
      {children}
      {hint && <span className="mt-1 block text-[11.5px] text-muted-foreground">{hint}</span>}
    </div>
  );
}

function Choice<T extends string>({ value, options, onChange, width = "w-44" }: { value: T; options: { id: T; label: string }[]; onChange: (v: T) => void; width?: string }) {
  return (
    <Select value={value} onValueChange={(v) => onChange(v as T)}>
      <SelectTrigger size="sm" className={`h-8 ${width} text-[12px]`}><SelectValue /></SelectTrigger>
      <SelectContent>
        {options.map((o) => <SelectItem key={o.id} value={o.id}>{o.label}</SelectItem>)}
      </SelectContent>
    </Select>
  );
}

function problem(d: ScheduleInput): string | null {
  if (!d.name.trim()) return "Give it a name.";
  if (!d.repoId) return "Pick a repository.";
  if (!d.prompt.trim()) return "Write the prompt.";
  return specProblem(d.spec);
}

/** Add or edit one scheduled prompt. */
export function ScheduleForm({ initial, repos, onDone }: { initial: ScheduleInput; repos: Repo[]; onDone: () => void }) {
  const [draft, setDraft] = useState<ScheduleInput>(initial);
  const save = useSaveSchedule();
  const set = (patch: Partial<ScheduleInput>) => setDraft((d) => ({ ...d, ...patch }));
  const why = problem(draft);
  const isNew = initial.id === null;

  return (
    <div className="space-y-3">
      <div className="grid gap-3 sm:grid-cols-2">
        <Field label="Name">
          <Input value={draft.name} onChange={(e) => set({ name: e.target.value })} placeholder="Morning triage" className="h-8 text-[12.5px]" />
        </Field>
        <Field label="Repository">
          <RepoPicker repos={repos} value={draft.repoId || null} onChange={(repoId) => set({ repoId: repoId ?? 0 })} />
        </Field>
      </div>
      <Field label="Prompt">
        <Textarea value={draft.prompt} onChange={(e) => set({ prompt: e.target.value })} rows={4} placeholder="What the agent should do each time" className="text-[12.5px]" />
      </Field>
      <Field label="Schedule" hint="Times are in this Mac’s time zone. A run missed while Dossier was closed or the Mac was asleep runs once later if it is less than 12 hours late, and is skipped otherwise.">
        <SpecPicker spec={draft.spec} onChange={(spec) => set({ spec })} />
      </Field>
      <div className="grid gap-3 sm:grid-cols-2">
        <Field
          label="Each run"
          hint={draft.target === "continue" ? "The prompt is sent as a follow-up to one long-lived thread, which is never settled or cleaned up on its own." : "Each run starts a new thread and worktree."}
        >
          <Choice<Target> value={draft.target} options={TARGETS} onChange={(target) => set({ target })} />
        </Field>
        <Field label="Model">
          <Choice value={draft.model} options={MODELS} onChange={(v) => set({ model: normaliseModel(v) })} width="w-40" />
        </Field>
        <Field label="Permissions">
          <Choice value={PERMISSION_MODES.find((p) => p.id === draft.permissionMode)?.id ?? "auto"} options={PERMISSION_MODES} onChange={(permissionMode) => set({ permissionMode })} width="w-40" />
        </Field>
        <Field label="Effort">
          <Choice
            value={normaliseEffort(draft.effort)}
            options={EFFORTS}
            onChange={(v) => set({ effort: v === "default" ? null : v })}
            width="w-40"
          />
        </Field>
      </div>
      <div className="flex flex-wrap items-center gap-2">
        <Button size="sm" disabled={!!why || save.isPending} onClick={() => save.mutate(draft, { onSuccess: onDone })}>
          {isNew ? "Add scheduled prompt" : "Save"}
        </Button>
        <Button size="sm" variant="ghost" onClick={onDone}>
          Cancel
        </Button>
        {why && <span className="text-[11.5px] text-muted-foreground">{why}</span>}
      </div>
    </div>
  );
}
