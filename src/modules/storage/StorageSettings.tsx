import { useQueryClient } from "@tanstack/react-query";
import { ShieldCheck } from "lucide-react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import { SETTING_KEYS } from "@/lib/bindings";
import { errorMessage } from "@/lib/ipc";
import { useSetSetting, useSetting } from "@/lib/settings";
import { keys, storageApi } from "./api";
import { ChromeCleanup } from "./ChromeCleanup";

/**
 * Settings → Storage: whether scans include the folders macOS guards with
 * prompts, and the monthly cleanup of Chrome's old update copies.
 */
export function StorageSettings() {
  const qc = useQueryClient();
  const include = useSetting<boolean>(SETTING_KEYS.storageIncludePrivate, false);
  const save = useSetSetting<boolean>(SETTING_KEYS.storageIncludePrivate);
  const put = (next: boolean) =>
    save.mutate(next, {
      onSuccess: () => void qc.invalidateQueries({ queryKey: keys.all }),
      onError: (e) => toast.error(`Could not save: ${errorMessage(e)}`),
    });
  const openPane = () => storageApi.openFullDiskAccess().catch((e) => toast.error(errorMessage(e)));
  return (
    <div className="space-y-3 text-[13px]">
      <label className="flex items-start gap-3">
        <Switch checked={include} onCheckedChange={put} className="mt-0.5" />
        <span>
          <span className="block">Include private folders (Desktop, Documents, Downloads…)</span>
          <span className="block text-[12px] leading-relaxed text-muted-foreground">
            This is off by default, so a scan never makes macOS ask for permission. When you turn it on, the next scan you start
            makes macOS ask once for each private folder, such as Desktop, Documents, Downloads and other apps' data. Giving
            Dossier Full Disk Access in System Settings under Privacy & Security avoids all of those prompts. Scheduled rescans
            include these folders only after a scan you started has already asked.
          </span>
        </span>
      </label>
      <Button size="sm" variant="outline" onClick={openPane}>
        <ShieldCheck /> Open Full Disk Access settings
      </Button>
      <div className="pt-3">
        <ChromeCleanup />
      </div>
    </div>
  );
}
