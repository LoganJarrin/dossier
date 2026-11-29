import { Input } from "@/components/ui/input";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { from12h, MAX_EVERY_HOURS, SPEC_KINDS, to12h, withKind, type Spec, type SpecKind } from "./labels";

const HOURS = Array.from({ length: 12 }, (_, i) => i + 1);
const MINUTE_STEP = 5;

function minuteOptions(current: number): number[] {
  const steps = Array.from({ length: 60 / MINUTE_STEP }, (_, i) => i * MINUTE_STEP);
  return steps.includes(current) ? steps : [...steps, current].sort((a, b) => a - b);
}

/** Hour, minute and AM/PM, for minutes after local midnight. */
function TimePicker({ at, onChange }: { at: number; onChange: (at: number) => void }) {
  const c = to12h(at);
  const set = (patch: Partial<typeof c>) => onChange(from12h({ ...c, ...patch }));
  return (
    <div className="flex items-center gap-1">
      <Select value={String(c.hour)} onValueChange={(v) => set({ hour: Number(v) })}>
        <SelectTrigger size="sm" className="h-8 w-16 text-[12px]" aria-label="Hour"><SelectValue /></SelectTrigger>
        <SelectContent>
          {HOURS.map((h) => <SelectItem key={h} value={String(h)}>{h}</SelectItem>)}
        </SelectContent>
      </Select>
      <span className="text-muted-foreground">:</span>
      <Select value={String(c.minute)} onValueChange={(v) => set({ minute: Number(v) })}>
        <SelectTrigger size="sm" className="h-8 w-16 text-[12px]" aria-label="Minute"><SelectValue /></SelectTrigger>
        <SelectContent>
          {minuteOptions(c.minute).map((m) => <SelectItem key={m} value={String(m)}>{String(m).padStart(2, "0")}</SelectItem>)}
        </SelectContent>
      </Select>
      <Select value={c.pm ? "pm" : "am"} onValueChange={(v) => set({ pm: v === "pm" })}>
        <SelectTrigger size="sm" className="h-8 w-20 text-[12px]" aria-label="AM or PM"><SelectValue /></SelectTrigger>
        <SelectContent>
          <SelectItem value="am">AM</SelectItem>
          <SelectItem value="pm">PM</SelectItem>
        </SelectContent>
      </Select>
    </div>
  );
}

/** A preset and its time (or interval). */
export function SpecPicker({ spec, onChange }: { spec: Spec; onChange: (spec: Spec) => void }) {
  return (
    <div className="flex flex-wrap items-center gap-2">
      <Select value={spec.kind} onValueChange={(v) => onChange(withKind(spec, v as SpecKind))}>
        <SelectTrigger size="sm" className="h-8 w-36 text-[12px]"><SelectValue /></SelectTrigger>
        <SelectContent>
          {SPEC_KINDS.map((k) => <SelectItem key={k.id} value={k.id}>{k.label}</SelectItem>)}
        </SelectContent>
      </Select>
      {spec.kind === "every_hours" ? (
        <label className="flex items-center gap-2 text-[12.5px]">
          every
          <Input
            type="number"
            min={1}
            max={MAX_EVERY_HOURS}
            value={spec.hours}
            onChange={(e) => onChange({ kind: "every_hours", hours: Number(e.target.value) })}
            className="h-8 w-16 text-[12.5px]"
          />
          {spec.hours === 1 ? "hour" : "hours"}
        </label>
      ) : (
        <>
          <span className="text-[12.5px] text-muted-foreground">at</span>
          <TimePicker at={spec.at} onChange={(at) => onChange({ kind: spec.kind, at })} />
        </>
      )}
    </div>
  );
}
