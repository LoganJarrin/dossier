import { useState } from "react";
import { Pencil, Plus, Trash2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { SETTING_KEYS } from "@/lib/bindings";
import { useSetSetting, useSetting } from "@/lib/settings";
import type { Repo } from "../api";
import { shortPath } from "../format";
import { useRemoteStatus, useRepoMutations, useRepos } from "../hooks";
import { RepoAvatar } from "../components/StatusDot";
import { AgentCache } from "./AgentCache";
import { HooksInstall } from "./HooksInstall";
import { DefaultModelSetting, RepoModelSelect, UsageGuardSettings } from "./ModelSettings";
import { DefaultModeSetting, SendKeySetting } from "./ComposerSettings";
import { RepoForm } from "./RepoForm";
import { SystemSettings } from "./SystemSettings";
import { WorktreeLifecycleSettings } from "../lifecycle/WorktreeLifecycleSettings";

function SettingNumber({ label, k, fallback, min, max, step = 1, hint }: { label: string; k: string; fallback: number; min: number; max: number; step?: number; hint?: string }) {
  const value = useSetting<number>(k, fallback);
  const set = useSetSetting<number>(k);
  return (
    <label className="block text-[12.5px]">
      <span className="micro-label mb-1 block">{label}</span>
      <Input type="number" min={min} max={max} step={step} defaultValue={value} key={value} onBlur={(e) => { const n = Number(e.target.value); if (!Number.isNaN(n) && n !== value) set.mutate(Math.min(max, Math.max(min, n))); }} className="w-32 tabular" />
      {hint && <span className="mt-1 block text-[11.5px] text-muted-foreground">{hint}</span>}
    </label>
  );
}

function SettingText({ label, k, placeholder, hint }: { label: string; k: string; placeholder: string; hint?: string }) {
  const value = useSetting<string>(k, "");
  const set = useSetSetting<string>(k);
  return (
    <label className="block text-[12.5px]">
      <span className="micro-label mb-1 block">{label}</span>
      <Input defaultValue={value} key={value} placeholder={placeholder} onBlur={(e) => e.target.value !== value && set.mutate(e.target.value)} className="font-mono text-[12px]" />
      {hint && <span className="mt-1 block text-[11.5px] text-muted-foreground">{hint}</span>}
    </label>
  );
}

function RepoRow({ repo, onEdit }: { repo: Repo; onEdit: () => void }) {
  const { remove } = useRepoMutations();
  const status = useRemoteStatus();
  const rc = status.data?.[repo.id];
  return (
    <li className="flex items-center gap-3 py-2 text-[12.5px]">
      <RepoAvatar name={repo.name} size={18} />
      <div className="min-w-0 flex-1">
        <p className="flex items-center gap-2">
          <span className={repo.enabled ? "" : "text-muted-foreground line-through"}>{repo.name}</span>
          {repo.remote && <span className="font-mono text-[11px] text-muted-foreground">{repo.remote}</span>}
          {repo.remoteControl && (
            <span className={`rounded border px-1 text-[10.5px] ${rc?.running ? "text-done" : "text-needs"}`} title={rc?.lastError ?? ""}>
              claude.ai {rc?.running ? "on" : rc?.lastError ? "error" : "starting"}
            </span>
          )}
        </p>
        <p className="truncate font-mono text-[11px] text-muted-foreground">{shortPath(repo.path)} · {repo.defaultBranch}</p>
      </div>
      <RepoModelSelect repoId={repo.id} />
      <Button size="icon-xs" variant="ghost" onClick={onEdit} title="Edit"><Pencil /></Button>
      <Button size="icon-xs" variant="ghost" title="Remove" onClick={() => confirm(`Remove ${repo.name} from Dossier? Threads and worktrees stay on disk.`) && remove.mutate(repo.id)}><Trash2 /></Button>
    </li>
  );
}

/** Settings block "Repositories & agents". */
export function RepoSettings() {
  const repos = useRepos();
  const { add, update } = useRepoMutations();
  const [editing, setEditing] = useState<Repo | "new" | null>(null);
  return (
    <div className="space-y-5">
      <ul className="divide-y">
        {(repos.data ?? []).map((r) =>
          editing !== "new" && editing?.id === r.id ? (
            <li key={r.id} className="py-2">
              <RepoForm initial={r} pending={update.isPending} onCancel={() => setEditing(null)} onSubmit={(input) => update.mutate({ id: r.id, input }, { onSuccess: () => setEditing(null) })} />
            </li>
          ) : (
            <RepoRow key={r.id} repo={r} onEdit={() => setEditing(r)} />
          ),
        )}
      </ul>
      {editing === "new" ? (
        <RepoForm pending={add.isPending} onCancel={() => setEditing(null)} onSubmit={(input) => add.mutate(input, { onSuccess: () => setEditing(null) })} />
      ) : (
        <Button size="sm" variant="outline" onClick={() => setEditing("new")}><Plus />Add repository</Button>
      )}
      <div className="grid gap-4 sm:grid-cols-2">
        <SettingNumber label="Max concurrent agents" k={SETTING_KEYS.agentsMaxConcurrent} fallback={2} min={1} max={4} hint="Runs queue beyond this. Starts also pause while swap is nearly full." />
        <SettingNumber label="Budget cap per run (USD)" k={SETTING_KEYS.agentsMaxBudgetUsd} fallback={0} min={0} max={200} step={0.5} hint="0 means no cap (--max-budget-usd)." />
        <SettingText label="Claude CLI path" k={SETTING_KEYS.agentsClaudePath} placeholder="auto-detect from PATH" hint="Override when claude is installed somewhere unusual." />
        <DefaultModelSetting />
        <DefaultModeSetting />
        <SendKeySetting />
      </div>
      <SystemSettings />
      <UsageGuardSettings />
      <WorktreeLifecycleSettings />
      <AgentCache />
      <HooksInstall />
    </div>
  );
}
