import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { SETTING_KEYS } from "@/lib/bindings";
import { useSetSetting } from "@/lib/settings";
import { PERMISSION_MODES, type PermissionMode } from "../api";
import { SEND_KEYS, type SendKey } from "../composer/keys";
import { useDefaultPermissionMode, useSendKey } from "../composer/settings";

/** The permission mode the Home composer starts new threads in; quick capture keeps its own. */
export function DefaultModeSetting() {
  const mode = useDefaultPermissionMode();
  const set = useSetSetting<PermissionMode>(SETTING_KEYS.agentsDefaultPermissionMode);
  return (
    <label className="block text-[12.5px]">
      <span className="micro-label mb-1 block">Default permission mode</span>
      <Select value={mode} onValueChange={(v) => set.mutate(v as PermissionMode)}>
        <SelectTrigger size="sm" className="w-40"><SelectValue /></SelectTrigger>
        <SelectContent>{PERMISSION_MODES.map((m) => <SelectItem key={m.id} value={m.id}>{m.label}</SelectItem>)}</SelectContent>
      </Select>
      <span className="mt-1 block text-[11.5px] text-muted-foreground">New threads start in this mode. Quick capture keeps its own default.</span>
    </label>
  );
}

/** Enter-to-send or ⌘↵-to-send in every agent composer. */
export function SendKeySetting() {
  const sendKey = useSendKey();
  const set = useSetSetting<SendKey>(SETTING_KEYS.agentsSendKey);
  return (
    <label className="block text-[12.5px]">
      <span className="micro-label mb-1 block">Send key</span>
      <Select value={sendKey} onValueChange={(v) => set.mutate(v as SendKey)}>
        <SelectTrigger size="sm" className="w-56"><SelectValue /></SelectTrigger>
        <SelectContent>{SEND_KEYS.map((k) => <SelectItem key={k.id} value={k.id}>{k.label}</SelectItem>)}</SelectContent>
      </Select>
      <span className="mt-1 block text-[11.5px] text-muted-foreground">In the composer, ⌘⇧M opens the model picker and ⌘⇧A cycles the permission mode.</span>
    </label>
  );
}
