import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Loader2, Trash2 } from "lucide-react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import { SETTING_KEYS } from "@/lib/bindings";
import { formatBytes, plural } from "@/lib/format";
import { errorMessage } from "@/lib/ipc";
import { useSetSetting, useSetting } from "@/lib/settings";
import { keys, storageApi, type ChromeCleanupRun, type ChromeCleanupStatus } from "./api";

/** "Dec 12, 2026, 4:30 PM" (the app's locale patch keeps it US and 12-hour). */
function when(iso: string): string {
  return new Date(iso).toLocaleString("en-US", { month: "short", day: "numeric", year: "numeric", hour: "numeric", minute: "2-digit", hour12: true });
}

function lastRunLine(s: ChromeCleanupStatus): string {
  if (!s.lastRun) return "It has not run yet.";
  const what = s.lastCount > 0 ? `cleared ${plural(s.lastCount, "copy", "copies")} (${formatBytes(s.lastBytes)})` : "found nothing to clear";
  return `It last ran on ${when(s.lastRun)} and ${what}.`;
}

function resultToast(run: ChromeCleanupRun) {
  if (run.count > 0) toast.success(`Cleared ${plural(run.count, "old Chrome update copy", "old Chrome update copies")} (${formatBytes(run.bytes)})`);
  else if (run.errors.length === 0) toast.success("There were no old Chrome update copies to clear.");
  if (run.errors.length > 0) toast.error(run.errors[0]);
}

/** Settings → Storage: the monthly cleanup of Chrome's old update copies (macOS only). */
export function ChromeCleanup() {
  const qc = useQueryClient();
  const status = useQuery({ queryKey: keys.chrome, queryFn: storageApi.chromeStatus });
  const enabled = useSetting<boolean>(SETTING_KEYS.storageChromeCleanup, true);
  const save = useSetSetting<boolean>(SETTING_KEYS.storageChromeCleanup);
  const clean = useMutation({
    mutationFn: storageApi.chromeCleanNow,
    onSuccess: resultToast,
    onError: (e) => toast.error(errorMessage(e)),
    onSettled: () => void qc.invalidateQueries({ queryKey: keys.all }),
  });
  if (!status.data?.supported) return null;
  const put = (next: boolean) => save.mutate(next, { onError: (e) => toast.error(`Could not save: ${errorMessage(e)}`) });
  return (
    <div className="space-y-3 text-[13px]">
      <label className="flex items-start gap-3">
        <Switch checked={enabled} onCheckedChange={put} className="mt-0.5" />
        <span>
          <span className="block">Clear old Chrome update copies every month</span>
          <span className="block text-[12px] leading-relaxed text-muted-foreground">
            Each time Google Chrome updates, it leaves a full copy of itself of about 1 GB in a system temporary folder and never
            removes the old ones. Once a month Dossier deletes every copy except the newest, which is the one Chrome runs from, and
            tells you how much space it freed. {lastRunLine(status.data)}
          </span>
        </span>
      </label>
      <Button size="sm" variant="outline" onClick={() => clean.mutate()} disabled={clean.isPending}>
        {clean.isPending ? <Loader2 className="animate-spin" /> : <Trash2 />} Clean now
      </Button>
    </div>
  );
}
