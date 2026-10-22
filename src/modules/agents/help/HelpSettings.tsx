import { toast } from "sonner";
import { Switch } from "@/components/ui/switch";
import { SETTING_KEYS } from "@/lib/bindings";
import { errorMessage } from "@/lib/ipc";
import { useSetSetting, useSettingState } from "@/lib/settings";
import { AUTO_APPROVABLE, DEFAULT_AUTO, readAutoList, toggleAuto, type HelpAction } from "./format";

/** Settings → Help requests: which actions Dossier may approve on its own. */
export function HelpSettings() {
  const { value: raw, ready } = useSettingState<unknown>(SETTING_KEYS.agentsHelpAutoApprove, DEFAULT_AUTO);
  const list = readAutoList(raw);
  const save = useSetSetting<HelpAction[]>(SETTING_KEYS.agentsHelpAutoApprove);
  const set = (action: HelpAction, on: boolean) =>
    save.mutate(toggleAuto(list, action, on), { onError: (e) => toast.error(errorMessage(e)) });
  return (
    <div className="space-y-3 text-[12.5px]">
      <p className="text-muted-foreground">
        Agents run in a strict sandbox without your GitHub or Vercel credentials. When they get stuck, they ask Dossier through
        a help request, and Dossier carries out what you approve with your own credentials before resuming the thread. Opening a
        pull request, questions and manual steps always wait for you.
      </p>
      <ul className="divide-y rounded-md border">
        {AUTO_APPROVABLE.map((a) => (
          <li key={a.action} className="flex items-start gap-3 px-3 py-2">
            <div className="min-w-0 flex-1">
              <p className="font-medium">Approve {a.label.toLowerCase()} automatically</p>
              <p className="text-[11.5px] text-muted-foreground">{a.hint}</p>
            </div>
            <Switch checked={list.includes(a.action)} onCheckedChange={(on) => set(a.action, on)} disabled={!ready || save.isPending} aria-label={a.label} />
          </li>
        ))}
      </ul>
    </div>
  );
}
