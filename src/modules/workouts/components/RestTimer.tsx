import { useEffect, useState } from "react";
import { Timer, X } from "lucide-react";
import { toast } from "sonner";
import { useTraining } from "../store";

function mmss(ms: number): string {
  const s = Math.max(0, Math.ceil(ms / 1000));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}

/** Counts down after a set is completed; toasts when the rest is over. */
export function RestTimer() {
  const { rest, stopRest } = useTraining();
  const [now, setNow] = useState(() => Date.now());

  useEffect(() => {
    if (!rest) return;
    setNow(Date.now()); // a new rest shows its full time at once, not the last one's clock
    const id = window.setInterval(() => {
      const t = Date.now();
      setNow(t);
      if (t >= rest.endsAt) {
        window.clearInterval(id);
        stopRest();
        toast(`Rest over — next set of ${rest.label}.`);
      }
    }, 250);
    return () => window.clearInterval(id);
  }, [rest, stopRest]);

  if (!rest) return null;
  const left = rest.endsAt - now;
  const frac = Math.max(0, Math.min(1, left / (rest.seconds * 1000)));
  return (
    <div className="flex items-center gap-2 rounded-md border bg-card px-2 py-1 text-[12px]" aria-live="polite">
      <Timer className="size-3.5 text-running" />
      <span className="font-mono tabular">{mmss(left)}</span>
      <span className="h-1 w-12 overflow-hidden rounded-full bg-muted">
        <span className="block h-full bg-running" style={{ width: `${frac * 100}%` }} />
      </span>
      <button type="button" onClick={stopRest} aria-label="Stop rest timer" className="text-muted-foreground hover:text-foreground">
        <X className="size-3.5" />
      </button>
    </div>
  );
}
