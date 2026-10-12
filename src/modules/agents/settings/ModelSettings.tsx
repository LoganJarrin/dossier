import { useQueryClient } from "@tanstack/react-query";
import { Input } from "@/components/ui/input";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { Switch } from "@/components/ui/switch";
import { SETTING_KEYS } from "@/lib/bindings";
import { useSetSetting, useSetting, useSettingState } from "@/lib/settings";
import { MODELS, normaliseModel, type Model } from "../api";
import { keys } from "../hooks";

const INHERIT = "__inherit__";

function ModelSelect({ value, onChange, inherit, className, disabled }: { value: string; onChange: (v: string) => void; inherit?: boolean; className?: string; disabled?: boolean }) {
  return (
    <Select value={value} onValueChange={onChange} disabled={disabled}>
      <SelectTrigger size="sm" className={className ?? "w-40"}><SelectValue /></SelectTrigger>
      <SelectContent>
        {inherit && <SelectItem value={INHERIT}>Global default</SelectItem>}
        {MODELS.map((m) => <SelectItem key={m.id} value={m.id}>{m.label}</SelectItem>)}
      </SelectContent>
    </Select>
  );
}

/** Global default model for new threads (Auto unless changed). */
export function DefaultModelSetting() {
  const model = normaliseModel(useSetting<unknown>(SETTING_KEYS.agentsDefaultModel, "auto"));
  const set = useSetSetting<Model>(SETTING_KEYS.agentsDefaultModel);
  return (
    <label className="block text-[12.5px]">
      <span className="micro-label mb-1 block">Default model</span>
      <ModelSelect value={model} onChange={(v) => set.mutate(v as Model)} />
      <span className="mt-1 block text-[11.5px] text-muted-foreground">
        Auto sends diagnosis, performance, architecture, security and large refactors to Fable 5.1, and everything else to Opus 5.5.
      </span>
    </label>
  );
}

/** Per-repository default, stored as `agents.repoModels[repoId]`. */
export function RepoModelSelect({ repoId }: { repoId: number }) {
  const { value: all, ready } = useSettingState<Record<string, Model>>(SETTING_KEYS.agentsRepoModels, {});
  const set = useSetSetting<Record<string, Model>>(SETTING_KEYS.agentsRepoModels);
  const current = all[String(repoId)];
  const onChange = (v: string) => {
    const rest = Object.fromEntries(Object.entries(all).filter(([k]) => k !== String(repoId)));
    set.mutate(v === INHERIT ? rest : { ...rest, [String(repoId)]: v as Model });
  };
  return <ModelSelect value={current ? normaliseModel(current) : INHERIT} onChange={onChange} inherit disabled={!ready} className="h-7 w-36 text-[12px]" />;
}

/** Usage guard: hold threshold and auto-resume after a usage limit. */
export function UsageGuardSettings() {
  const qc = useQueryClient();
  const threshold = useSetting<number>(SETTING_KEYS.agentsUsageThresholdPct, 85);
  const setThreshold = useSetSetting<number>(SETTING_KEYS.agentsUsageThresholdPct);
  const autoResume = useSetting<boolean>(SETTING_KEYS.agentsAutoResume, true);
  const setAutoResume = useSetSetting<boolean>(SETTING_KEYS.agentsAutoResume);
  const refresh = () => qc.invalidateQueries({ queryKey: keys.usage });
  return (
    <div className="space-y-3">
      <p className="micro-label">Usage guard</p>
      <p className="text-[12px] leading-relaxed text-muted-foreground">
        Claude usage limits are shared with your other Claude Code sessions, so Dossier reads the limit state Claude Code reports
        while agents run. Queued agents wait once usage reaches the threshold, and an agent stopped by a limit is paused instead
        of failed, keeping its worktree and session.
      </p>
      <div className="flex flex-wrap items-end gap-6">
        <label className="block text-[12.5px]">
          <span className="micro-label mb-1 block">Hold queued runs at (%)</span>
          <Input
            type="number" min={50} max={100} defaultValue={threshold} key={threshold} className="w-32 tabular"
            onBlur={(e) => {
              const n = Number(e.target.value);
              if (!Number.isNaN(n) && n !== threshold) setThreshold.mutate(Math.min(100, Math.max(50, n)), { onSuccess: refresh });
            }}
          />
        </label>
        <label className="flex items-center gap-2 pb-1.5 text-[12.5px]">
          <Switch checked={autoResume} onCheckedChange={(v) => setAutoResume.mutate(v, { onSuccess: refresh })} aria-label="Resume paused agents automatically" />
          Resume paused agents two minutes after the limit resets
        </label>
      </div>
    </div>
  );
}
