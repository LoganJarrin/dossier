import { ArrowDown, ArrowUp } from "lucide-react";
import { toast } from "sonner";
import { Switch } from "@/components/ui/switch";
import { SETTING_KEYS } from "@/lib/bindings";
import { errorMessage } from "@/lib/ipc";
import { useSetSetting, useSettingState } from "@/lib/settings";
import { DEFAULT_BRIEF_SETTINGS, normaliseSettings, SECTION_LABELS, type BriefSettingsValue } from "./api";

/** Settings → Daily brief: per-section toggles, order, and the focus line. */
export function BriefSettings() {
  const { value: stored, ready } = useSettingState<BriefSettingsValue | null>(SETTING_KEYS.homeBrief, null);
  const value = normaliseSettings(stored ?? DEFAULT_BRIEF_SETTINGS);
  const save = useSetSetting<BriefSettingsValue>(SETTING_KEYS.homeBrief);
  const put = (next: BriefSettingsValue) => {
    if (!ready) return; // never write the defaults over settings that haven't loaded
    save.mutate(next, { onError: (e) => toast.error(`Could not save: ${errorMessage(e)}`) });
  };

  const toggle = (i: number, enabled: boolean) =>
    put({ ...value, sections: value.sections.map((s, j) => (j === i ? { ...s, enabled } : s)) });
  const move = (i: number, by: -1 | 1) => {
    const j = i + by;
    if (j < 0 || j >= value.sections.length) return;
    const sections = [...value.sections];
    [sections[i], sections[j]] = [sections[j], sections[i]];
    put({ ...value, sections });
  };

  return (
    <div className="space-y-4 text-[13px]">
      <p className="text-[12px] leading-relaxed text-muted-foreground">
        The brief sits under the composer on Home and gathers today from every module. Turn off the sections you do not
        want and arrange the rest in the order you read them.
      </p>
      <ul className="divide-y divide-hairline rounded-md border">
        {value.sections.map((s, i) => (
          <li key={s.id} className="flex items-center gap-3 px-3 py-2">
            <Switch
              checked={s.enabled}
              onCheckedChange={(v) => toggle(i, v)}
              aria-label={`Show ${SECTION_LABELS[s.id]}`}
            />
            <span className={s.enabled ? "" : "text-muted-foreground"}>{SECTION_LABELS[s.id]}</span>
            <span className="ml-auto flex gap-1">
              <button
                type="button"
                aria-label={`Move ${SECTION_LABELS[s.id]} up`}
                disabled={i === 0}
                onClick={() => move(i, -1)}
                className="rounded p-1 text-muted-foreground hover:bg-muted hover:text-foreground disabled:opacity-30"
              >
                <ArrowUp className="size-3.5" />
              </button>
              <button
                type="button"
                aria-label={`Move ${SECTION_LABELS[s.id]} down`}
                disabled={i === value.sections.length - 1}
                onClick={() => move(i, 1)}
                className="rounded p-1 text-muted-foreground hover:bg-muted hover:text-foreground disabled:opacity-30"
              >
                <ArrowDown className="size-3.5" />
              </button>
            </span>
          </li>
        ))}
      </ul>
      <label className="flex items-start gap-3">
        <Switch checked={value.focus} onCheckedChange={(focus) => put({ ...value, focus })} className="mt-0.5" />
        <span>
          <span className="block">Focus for today</span>
          <span className="block text-[12px] leading-relaxed text-muted-foreground">
            Once a day, Claude reads the brief's titles and counts and suggests one sentence to focus on. It uses your
            Anthropic key, or the Claude CLI when no key is saved, and never sees mail text or addresses.
          </span>
        </span>
      </label>
    </div>
  );
}
