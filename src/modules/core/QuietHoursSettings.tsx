import { TimeInput12 } from "@/components/dossier/TimeInput12";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Switch } from "@/components/ui/switch";
import { errorMessage } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { commands } from "@/lib/bindings";
import type { QuietHours_Serialize, QuietStatus_Serialize } from "@/lib/bindings";
export type QuietHours = QuietHours_Serialize;
export type QuietStatus = QuietStatus_Serialize;

const KEY = ["core", "quiet"] as const;
const DAYS = [
  ["mon", "Mon"],
  ["tue", "Tue"],
  ["wed", "Wed"],
  ["thu", "Thu"],
  ["fri", "Fri"],
  ["sat", "Sat"],
  ["sun", "Sun"],
] as const;

export function useQuietStatus() {
  return useQuery({
    queryKey: KEY,
    queryFn: () => commands.quietGet(),
    refetchInterval: 60_000,
  });
}

function QuietBadge({ quiet }: { quiet: boolean }) {
  return (
    <span
      className={cn(
        "inline-flex items-center gap-1.5 rounded-full border px-2 py-0.5 text-[11.5px]",
        quiet ? "text-foreground" : "text-muted-foreground",
      )}
    >
      <span className={cn("size-[7px] rounded-full", quiet ? "bg-running" : "bg-muted-foreground/40")} />
      {quiet ? "Quiet now" : "Not quiet"}
    </span>
  );
}

/** Settings → "Quiet hours". */
export function QuietHoursSettings() {
  const qc = useQueryClient();
  const q = useQuietStatus();
  const save = useMutation({
    mutationFn: (config: QuietHours) => commands.quietSet(config),
    onSuccess: (next) => qc.setQueryData(KEY, next),
  });
  if (q.isError) return <p className="text-[12.5px] text-failed">{errorMessage(q.error)}</p>;
  if (!q.data) return null;
  const cfg = q.data.config;
  const update = (patch: Partial<QuietHours>) => save.mutate({ ...cfg, ...patch });
  const toggleDay = (d: string) =>
    update({ days: cfg.days.includes(d) ? cfg.days.filter((x) => x !== d) : [...cfg.days, d] });

  return (
    <div className="space-y-5 text-[12.5px]">
      <label className="flex items-start justify-between gap-6">
        <span>
          <span className="flex items-center gap-2 text-foreground">
            Quiet hours <QuietBadge quiet={q.data.quietNow} />
          </span>
          <span className="mt-0.5 block text-[11.5px] text-muted-foreground">
            During these hours Dossier sends no notifications and the notch and menu bar stay calm, so school time is not
            interrupted. A window that ends earlier than it starts runs overnight.
          </span>
        </span>
        <Switch checked={cfg.enabled} disabled={save.isPending} onCheckedChange={(v) => update({ enabled: v })} />
      </label>

      <div className={cn("space-y-4", !cfg.enabled && "opacity-60")}>
        <div>
          <span className="micro-label mb-1.5 block">Days</span>
          <div className="inline-flex rounded-md border p-0.5">
            {DAYS.map(([id, label]) => (
              <button
                key={id}
                type="button"
                disabled={save.isPending}
                onClick={() => toggleDay(id)}
                aria-pressed={cfg.days.includes(id)}
                className={cn(
                  "rounded px-2.5 py-1 text-[12.5px] text-muted-foreground",
                  cfg.days.includes(id) && "bg-accent text-foreground",
                )}
              >
                {label}
              </button>
            ))}
          </div>
        </div>

        <div className="flex items-end gap-3">
          <label>
            <span className="micro-label mb-1 block">From</span>
            <TimeInput12 aria-label="From" value={cfg.start} onChange={(v) => v !== cfg.start && update({ start: v })} />
          </label>
          <label>
            <span className="micro-label mb-1 block">Until</span>
            <TimeInput12 aria-label="Until" value={cfg.end} onChange={(v) => v !== cfg.end && update({ end: v })} />
          </label>
        </div>

        <label className="flex items-start justify-between gap-6">
          <span>
            <span className="block text-foreground">Let agents that need you through</span>
            <span className="mt-0.5 block text-[11.5px] text-muted-foreground">
              Permission prompts and questions from agents still notify you and show amber in the notch, because an agent
              waiting on you cannot carry on by itself.
            </span>
          </span>
          <Switch
            checked={cfg.allowAgentsNeedingYou}
            disabled={save.isPending}
            onCheckedChange={(v) => update({ allowAgentsNeedingYou: v })}
          />
        </label>
      </div>
      {save.error && <p className="text-[11.5px] text-failed">{errorMessage(save.error)}</p>}
    </div>
  );
}
