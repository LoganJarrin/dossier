import { useState } from "react";
import { Plus, Trash2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Textarea } from "@/components/ui/textarea";
import { today } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { api, useDietVersions, useWorkoutsMutation } from "../api";
import { Hint, Section } from "../components/primitives";
import { prettyDate } from "../format";
import type { DietVersion, Meal } from "../types";

const slug = (s: string) => s.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "") || "meal";

function MealEditor({ m, onChange, onRemove }: { m: Meal; onChange: (m: Meal) => void; onRemove: () => void }) {
  return (
    <div className="space-y-1.5 rounded-md border p-2.5">
      <div className="flex gap-1.5">
        <Input value={m.name} onChange={(e) => onChange({ ...m, name: e.target.value })} placeholder="Meal name" className="h-7 text-[12.5px]" />
        <Input value={m.protein} onChange={(e) => onChange({ ...m, protein: Number(e.target.value) || 0 })} inputMode="decimal" aria-label="Protein (g)" className="h-7 w-20 font-mono text-[12.5px]" />
        <Input value={m.calories} onChange={(e) => onChange({ ...m, calories: Number(e.target.value) || 0 })} inputMode="decimal" aria-label="Calories" className="h-7 w-20 font-mono text-[12.5px]" />
        <Button variant="ghost" size="icon-sm" aria-label="Remove meal" onClick={onRemove}><Trash2 /></Button>
      </div>
      <Input value={m.time} onChange={(e) => onChange({ ...m, time: e.target.value })} placeholder="When, e.g. morning · smoothie" className="h-7 text-[12.5px]" />
      <Textarea
        value={m.components.join("\n")}
        onChange={(e) => onChange({ ...m, components: e.target.value.split("\n") })}
        rows={3}
        placeholder="One component per line"
        className="text-[12.5px]"
      />
      <label className="flex items-center gap-1.5 text-[12px] text-muted-foreground">
        <input type="checkbox" checked={m.snack} onChange={(e) => onChange({ ...m, snack: e.target.checked })} /> snack
      </label>
    </div>
  );
}

function VersionDialog({ initial, onClose }: { initial: DietVersion; onClose: () => void }) {
  const [v, setV] = useState<DietVersion>(initial);
  const save = useWorkoutsMutation(api.upsertDiet, "Diet plan saved.");
  const setMeal = (i: number, m: Meal) => setV({ ...v, meals: v.meals.map((x, j) => (j === i ? m : x)) });
  const addMeal = () =>
    setV({ ...v, meals: [...v.meals, { id: `meal-${v.meals.length + 1}`, name: "", time: "", components: [], calories: 0, protein: 0, snack: false }] });
  const submit = () => {
    const meals = v.meals.map((m) => ({
      ...m,
      id: m.id || slug(m.name),
      components: m.components.map((c) => c.trim()).filter(Boolean),
    }));
    save.mutate({ ...v, meals }, { onSuccess: onClose });
  };
  const total = v.meals.reduce((a, m) => ({ p: a.p + m.protein, c: a.c + m.calories }), { p: 0, c: 0 });
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="max-h-[85vh] overflow-y-auto sm:max-w-[620px]">
        <DialogHeader>
          <DialogTitle>Diet plan</DialogTitle>
        </DialogHeader>
        <div className="flex gap-2">
          <Input type="date" value={v.from} onChange={(e) => setV({ ...v, from: e.target.value })} className="h-8 w-40" aria-label="Effective from" />
          <Input value={v.label} onChange={(e) => setV({ ...v, label: e.target.value })} placeholder="Label" className="h-8" />
        </div>
        <Hint>
          The plan applies from this date until the next plan starts, so earlier days keep their own targets. Saving
          with an existing date replaces that plan.
        </Hint>
        <div className="space-y-2">
          {v.meals.map((m, i) => (
            <MealEditor key={i} m={m} onChange={(x) => setMeal(i, x)} onRemove={() => setV({ ...v, meals: v.meals.filter((_, j) => j !== i) })} />
          ))}
        </div>
        <DialogFooter className="items-center sm:justify-between">
          <span className="font-mono text-[12px] tabular text-muted-foreground">{total.p}g · {total.c} cal</span>
          <span className="flex gap-2">
            <Button size="sm" variant="outline" onClick={addMeal}><Plus /> Meal</Button>
            <Button size="sm" disabled={!v.from || v.meals.length === 0 || save.isPending} onClick={submit}>Save plan</Button>
          </span>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

export function DietPlanEditor({ date }: { date: string }) {
  const { data } = useDietVersions();
  const del = useWorkoutsMutation(api.deleteDiet, "Plan deleted.");
  const [editing, setEditing] = useState<DietVersion | null>(null);
  const active = data?.reduce<DietVersion | null>((acc, v) => (v.from <= date ? v : acc), data[0] ?? null);
  return (
    <Section title="Plans" aside={data ? `${data.length}` : undefined}>
      {[...(data ?? [])].reverse().map((v) => (
        <div key={v.from} className="group flex items-center gap-2 py-1 text-[12.5px]">
          <button type="button" onClick={() => setEditing(v)} className={cn("flex-1 text-left hover:underline", v.from === active?.from && "font-medium")}>
            <span className="font-mono tabular">{v.from === "2000-01-01" ? "original" : prettyDate(v.from)}</span>
            <span className="ml-2 text-muted-foreground">{v.label}</span>
          </button>
          {data && data.length > 1 && (
            <button type="button" aria-label="Delete plan" className="text-faint opacity-0 hover:text-failed group-hover:opacity-100" onClick={() => del.mutate(v.from)}>
              <Trash2 className="size-3.5" />
            </button>
          )}
        </div>
      ))}
      <Button size="sm" variant="outline" className="mt-2" disabled={!active}
        onClick={() => active && setEditing({ ...active, from: today(), label: active.label })}>
        <Plus /> New plan from today
      </Button>
      {editing && <VersionDialog key={editing.from} initial={editing} onClose={() => setEditing(null)} />}
    </Section>
  );
}
