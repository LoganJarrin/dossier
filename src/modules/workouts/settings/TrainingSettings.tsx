import { useState } from "react";
import { Archive, Plus } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { api, useHabits, useTrainingProfile, useTrainingSettings, useWorkoutsMutation } from "../api";
import type { Habit, TrainingProfile } from "../types";
import { ExportPanel, ImportPanel } from "./ImportExport";

function Sub({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <div className="mb-6">
      <h3 className="mb-2 text-[13px] font-medium">{title}</h3>
      {children}
    </div>
  );
}

function Preferences() {
  const { data } = useTrainingSettings();
  const save = useWorkoutsMutation(api.patchSettings);
  if (!data) return null;
  return (
    <div className="space-y-2.5 text-[12.5px]">
      <label className="flex items-center gap-3">
        <Switch checked={data.autofill} onCheckedChange={(autofill) => save.mutate({ autofill })} />
        Show last session's weight × reps as placeholders in the logger
      </label>
      <label className="flex items-center gap-3">
        <Input
          key={data.restSeconds}
          defaultValue={data.restSeconds}
          inputMode="numeric"
          className="h-7 w-16 font-mono text-[12.5px]"
          onBlur={(e) => {
            const n = Math.max(0, Math.min(900, Number.parseInt(e.target.value, 10) || 0));
            if (n !== data.restSeconds) save.mutate({ restSeconds: n });
          }}
        />
        Rest timer after a completed set, in seconds (0 turns it off)
      </label>
    </div>
  );
}

function ProfileForm({ profile }: { profile: TrainingProfile }) {
  const [since, setSince] = useState(profile.since);
  const [gain, setGain] = useState(String(profile.targetWeeklyGain));
  const save = useWorkoutsMutation(api.saveProfile, "Saved.");
  const target = Number(gain);
  const ok = since !== "" && gain.trim() !== "" && Number.isFinite(target);
  return (
    <div className="space-y-2">
      <div className="flex flex-wrap items-center gap-1.5 text-[12px] text-muted-foreground">
        Training since
        <Input type="date" value={since} onChange={(e) => setSince(e.target.value)} aria-label="Training since" className="h-7 w-36 text-[12.5px]" />
        <span>·</span>
        <Input value={gain} onChange={(e) => setGain(e.target.value)} inputMode="decimal" aria-label="Weekly gain target (kg)" className="h-7 w-16 font-mono text-[12.5px]" />
        kg/week bodyweight target
        <Button size="sm" disabled={!ok} onClick={() => save.mutate({ since, targetWeeklyGain: target })}>Save</Button>
      </div>
      <p className="text-[11.5px] text-muted-foreground">
        Training is open-ended. The start date is shown as "Training since" and is the earliest day that history, the
        consistency calendar and the gain estimate look at.
      </p>
    </div>
  );
}

function Profile() {
  const { data } = useTrainingProfile();
  if (!data) return null;
  return <ProfileForm key={`${data.since}-${data.targetWeeklyGain}`} profile={data} />;
}

function HabitEditor({ h }: { h: Habit | null }) {
  const [name, setName] = useState(h?.name ?? "");
  const [detail, setDetail] = useState(h?.detail ?? "");
  const [schedule, setSchedule] = useState<Habit["schedule"]>(h?.schedule ?? "daily");
  const upsert = useWorkoutsMutation(api.upsertHabit);
  const save = (archived = h?.archived ?? false) =>
    upsert.mutate(
      { id: h?.id ?? null, name, detail, schedule, archived },
      {
        onSuccess: () => {
          if (h) return;
          setName("");
          setDetail("");
        },
      },
    );
  return (
    <div className="flex flex-wrap items-center gap-1.5">
      <Input value={name} onChange={(e) => setName(e.target.value)} placeholder="Habit" className="h-7 w-40 text-[12.5px]" />
      <Input value={detail} onChange={(e) => setDetail(e.target.value)} placeholder="Detail" className="h-7 min-w-[160px] flex-1 text-[12.5px]" />
      <select value={schedule} onChange={(e) => setSchedule(e.target.value as Habit["schedule"])}
        className="h-7 rounded-md border bg-transparent px-1.5 text-[12px]" aria-label="Schedule">
        <option value="daily">every day</option>
        <option value="training">training days</option>
      </select>
      <Button size="sm" variant={h ? "outline" : "default"} disabled={!name.trim()} onClick={() => save()}>
        {h ? "Save" : <><Plus /> Add</>}
      </Button>
      {h && (
        <Button size="icon-sm" variant="ghost" aria-label={h.archived ? "Restore" : "Archive"} onClick={() => save(!h.archived)}>
          <Archive />
        </Button>
      )}
    </div>
  );
}

function Habits() {
  const { data } = useHabits();
  return (
    <div className="space-y-1.5">
      {data?.map((h) => (
        <div key={h.id} className={h.archived ? "opacity-50" : undefined}>
          <HabitEditor h={h} />
        </div>
      ))}
      <HabitEditor key={data?.length ?? 0} h={null} />
    </div>
  );
}

export function TrainingSettings() {
  return (
    <div>
      <Sub title="Import history"><ImportPanel /></Sub>
      <Sub title="Export"><ExportPanel /></Sub>
      <Sub title="Training"><Profile /></Sub>
      <Sub title="Logger"><Preferences /></Sub>
      <Sub title="Habits"><Habits /></Sub>
    </div>
  );
}
