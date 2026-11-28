import { toast } from "sonner";
import { Switch } from "@/components/ui/switch";
import { commands, SETTING_KEYS } from "@/lib/bindings";
import { errorMessage } from "@/lib/ipc";
import { useSetSetting, useSettingState } from "@/lib/settings";

function SettingSwitch({ k, label }: { k: string; label: string }) {
  const { value, ready } = useSettingState<boolean>(k, true);
  const set = useSetSetting<boolean>(k);
  const toggle = (on: boolean) =>
    set.mutate(on, {
      onSuccess: () => void commands.ambientRefresh(),
      onError: (e) => toast.error(errorMessage(e)),
    });
  return (
    <label className="flex items-center gap-2 text-[12.5px]">
      <Switch checked={ready && value} onCheckedChange={toggle} disabled={!ready || set.isPending} />
      {label}
    </label>
  );
}

/** Keep-awake and Dock badge switches (ambient/system.rs applies them). */
export function SystemSettings() {
  return (
    <div className="space-y-2">
      <SettingSwitch k={SETTING_KEYS.agentsKeepAwake} label="Keep the Mac awake while agents work" />
      <p className="text-[11.5px] text-muted-foreground">
        While an agent is working, the Mac will not go to sleep on its own, although the display can still turn off. Closing
        the lid still puts it to sleep.
      </p>
      <SettingSwitch k={SETTING_KEYS.agentsDockBadge} label="Show what needs you on the Dock icon" />
      <p className="text-[11.5px] text-muted-foreground">
        The badge counts permission prompts, help requests and failed runs you have not reviewed yet, and it clears when there
        is nothing left.
      </p>
    </div>
  );
}
