import { useState } from "react";
import { Check, Star, X } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { cn } from "@/lib/utils";
import { api, useDay, useSavedFoods, useWorkoutsMutation } from "../api";
import { Chip, Hint, Meter, Section, StatRow } from "../components/primitives";
import { useTraining } from "../store";
import type { MealView } from "../types";
import { DietPlanEditor } from "./DietPlanEditor";
import { Pending } from "@/components/dossier/kit";

function FoodForm({ placeholder, initial, onSubmit, children }: {
  placeholder: string;
  initial?: { name: string; protein: number; calories: number } | null;
  onSubmit: (f: { name: string; protein: number; calories: number }) => Promise<unknown>;
  children?: React.ReactNode;
}) {
  const [name, setName] = useState(initial?.name ?? "");
  const [p, setP] = useState(initial ? String(initial.protein) : "");
  const [c, setC] = useState(initial ? String(initial.calories) : "");
  const ok = name.trim() !== "" && (p.trim() !== "" || c.trim() !== "");
  const submit = () => {
    if (!ok) return;
    // Cleared once saved; on failure (shown as a toast) the entry stays to fix or retry.
    onSubmit({ name: name.trim(), protein: Number(p) || 0, calories: Number(c) || 0 })
      .then(() => {
        setName("");
        setP("");
        setC("");
      })
      .catch(() => undefined);
  };
  const enter = (e: React.KeyboardEvent) => e.key === "Enter" && submit();
  return (
    <div className="flex flex-wrap items-center gap-1.5">
      <Input value={name} onChange={(e) => setName(e.target.value)} onKeyDown={enter} placeholder={placeholder} className="h-7 min-w-[180px] flex-1 text-[12.5px]" />
      <Input value={p} onChange={(e) => setP(e.target.value)} onKeyDown={enter} inputMode="decimal" placeholder="protein" className="h-7 w-20 font-mono text-[12.5px]" />
      <Input value={c} onChange={(e) => setC(e.target.value)} onKeyDown={enter} inputMode="decimal" placeholder="cal" className="h-7 w-20 font-mono text-[12.5px]" />
      {children}
      <Button size="sm" disabled={!ok} onClick={submit}>Set</Button>
    </div>
  );
}

function MealCard({ date, m }: { date: string; m: MealView }) {
  const [editing, setEditing] = useState(false);
  const setMeal = useWorkoutsMutation(api.setMeal);
  const setAlt = useWorkoutsMutation(api.setMealAlt);
  const eaten = m.status === "eaten" || m.status === "alt";
  const skipped = m.status === "skipped";
  const shown = m.alt ?? m;
  return (
    <div className={cn("border-b py-2.5 last:border-b-0", skipped && "opacity-60")}>
      <div className="flex items-center gap-2">
        <button type="button" aria-label={`Ate ${m.name}`}
          onClick={() => setMeal.mutate({ date, mealKey: m.key, status: m.status === "eaten" ? null : "eaten" })}
          className={cn("flex size-4 items-center justify-center rounded border", eaten && "border-done bg-done text-background")}>
          {eaten && <Check className="size-3" />}
        </button>
        <span className="text-[13px] font-medium">{shown.name}</span>
        {m.alt && <span className="rounded border px-1 text-[10.5px] text-muted-foreground">alt</span>}
        <span className="ml-auto font-mono text-[12px] tabular">
          <b className="font-medium">{shown.protein}g</b> · {shown.calories} cal
        </span>
        <Chip on={editing || !!m.alt} onClick={() => setEditing((e) => !e)}>alt</Chip>
        <Chip on={skipped} onClick={() => setMeal.mutate({ date, mealKey: m.key, status: skipped ? null : "skipped" })}>
          {skipped ? "skipped" : "skip"}
        </Chip>
      </div>
      <p className="mt-1 pl-6 text-[12px] text-muted-foreground">
        {skipped ? "Skipped." : m.alt ? `Had this instead of ${m.name}.` : m.components.join("  ·  ")}
      </p>
      {editing && (
        <div className="mt-2 pl-6">
          <FoodForm placeholder={`Instead of ${m.name}…`} initial={m.alt}
            onSubmit={(alt) => setAlt.mutateAsync({ date, mealKey: m.key, alt }).then(() => setEditing(false))}>
            {m.alt && (
              <Button size="sm" variant="ghost" onClick={() => setAlt.mutate({ date, mealKey: m.key, alt: null }, { onSuccess: () => setEditing(false) })}>
                Reset
              </Button>
            )}
          </FoodForm>
        </div>
      )}
    </div>
  );
}

function Extras({ date, extras }: { date: string; extras: { id: string; name: string; protein: number; calories: number }[] }) {
  const saved = useSavedFoods();
  const [star, setStar] = useState(false);
  const add = useWorkoutsMutation(api.addFood);
  const remove = useWorkoutsMutation(api.removeFood);
  const forget = useWorkoutsMutation(api.deleteSavedFood);
  return (
    <Section title="Off-plan">
      {extras.map((f) => (
        <div key={f.id} className="flex items-center gap-2 border-b border-hairline py-1.5 text-[13px]">
          <span>{f.name}</span>
          <span className="ml-auto font-mono text-[12px] tabular"><b className="font-medium">{f.protein}g</b> · {f.calories} cal</span>
          <Chip onClick={() => remove.mutate(f.id)}>remove</Chip>
        </div>
      ))}
      {!!saved.data?.length && (
        <div className="my-2 flex flex-wrap gap-1">
          {saved.data.map((f) => (
            <span key={f.id} className="inline-flex items-center rounded-md border text-[11.5px]">
              <button type="button" className="px-2 py-0.5 hover:bg-muted"
                onClick={() => add.mutate({ date, food: { name: f.name, protein: f.protein, calories: f.calories }, save: false })}>
                {f.name} <span className="font-mono text-muted-foreground">{f.protein}g</span>
              </button>
              <button type="button" aria-label={`Forget ${f.name}`} className="border-l px-1 text-faint hover:text-failed" onClick={() => forget.mutate(f.id)}>
                <X className="size-3" />
              </button>
            </span>
          ))}
        </div>
      )}
      <div className="mt-2">
        <FoodForm placeholder="Food (e.g. protein bar)" onSubmit={(food) => add.mutateAsync({ date, food, save: star }).then(() => setStar(false))}>
          <Chip on={star} onClick={() => setStar((s) => !s)} title="Save for quick add"><Star className="size-3" /></Chip>
        </FoodForm>
      </div>
    </Section>
  );
}

export function DietTab() {
  const date = useTraining((s) => s.date);
  const { data: day, error: dayError } = useDay(date);
  if (!day) return <Pending className="px-1 py-6" error={dayError} />;
  const { totals: t, targets: g } = day;
  return (
    <div className="grid gap-8 md:grid-cols-[1fr_300px]">
      <div>
        <StatRow k="protein" v={`${Math.round(t.protein)}`} sub={`/ ${g.protein}g`} accent={t.protein >= g.protein} />
        <Meter value={(t.protein / Math.max(1, g.protein)) * 100} className="mb-2" />
        <StatRow k="calories" v={`${Math.round(t.calories)}`} sub={`/ ${g.calories}`} />
        <Meter value={(t.calories / Math.max(1, g.calories)) * 100} className="mb-4" />
        <Section title="Plan" aside={`${t.eaten}/${day.meals.length} meals`}>
          {day.meals.map((m) => <MealCard key={m.key} date={date} m={m} />)}
        </Section>
        <Extras date={date} extras={day.extras} />
        <Hint>
          About {g.calories.toLocaleString("en-US")} cal and {g.protein}g protein across {day.meals.length} meals.
          Anything off-plan goes in the off-plan list and counts toward the day's totals.
        </Hint>
      </div>
      <aside>
        <DietPlanEditor date={date} />
      </aside>
    </div>
  );
}
