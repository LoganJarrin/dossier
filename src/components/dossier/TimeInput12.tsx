import { useMemo } from "react";
import { cn } from "@/lib/utils";

const HOURS = Array.from({ length: 12 }, (_, i) => i + 1);
const STEP_MINUTES = Array.from({ length: 12 }, (_, i) => i * 5);
const pad = (n: number) => String(n).padStart(2, "0");

type Props = {
  /** Stored 24-hour value, "HH:MM" (empty when unset). */
  value: string;
  onChange: (hhmm: string) => void;
  className?: string;
  "aria-label"?: string;
};

function split(value: string): { h12: number; minute: number; pm: boolean } {
  const m = /^(\d{1,2}):(\d{2})$/.exec(value);
  const h = m ? Number(m[1]) : 9;
  const minute = m ? Number(m[2]) : 0;
  return { h12: h % 12 === 0 ? 12 : h % 12, minute, pm: h >= 12 };
}

function join(h12: number, minute: number, pm: boolean): string {
  const h = (h12 % 12) + (pm ? 12 : 0);
  return `${pad(h)}:${pad(minute)}`;
}

const SELECT =
  "h-8 rounded-md border bg-transparent px-1.5 text-[12.5px] tabular text-foreground outline-none focus-visible:ring-2 focus-visible:ring-ring/50";

/** A 12-hour time picker (hour · minute · AM/PM). The system <input type="time"> follows the Mac's region and can show 24-hour time. */
export function TimeInput12({ value, onChange, className, ...rest }: Props) {
  const { h12, minute, pm } = split(value);
  const minutes = useMemo(
    () => (STEP_MINUTES.includes(minute) ? STEP_MINUTES : [...STEP_MINUTES, minute].sort((a, b) => a - b)),
    [minute],
  );
  return (
    <span role="group" aria-label={rest["aria-label"]} className={cn("inline-flex items-center gap-1", className)}>
      <select aria-label="Hour" className={SELECT} value={h12} onChange={(e) => onChange(join(Number(e.target.value), minute, pm))}>
        {HOURS.map((h) => (
          <option key={h} value={h}>
            {h}
          </option>
        ))}
      </select>
      <span className="text-muted-foreground">:</span>
      <select aria-label="Minute" className={SELECT} value={minute} onChange={(e) => onChange(join(h12, Number(e.target.value), pm))}>
        {minutes.map((m) => (
          <option key={m} value={m}>
            {pad(m)}
          </option>
        ))}
      </select>
      <select aria-label="AM or PM" className={SELECT} value={pm ? "PM" : "AM"} onChange={(e) => onChange(join(h12, minute, e.target.value === "PM"))}>
        <option value="AM">AM</option>
        <option value="PM">PM</option>
      </select>
    </span>
  );
}
