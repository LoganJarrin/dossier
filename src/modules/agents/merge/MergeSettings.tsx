import { useState } from "react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { Switch } from "@/components/ui/switch";
import { MERGE_METHODS, type MergeMethod } from "./api";
import { useRepoMergeSettings, useSaveRepoMergeSettings, useSetPrWatch } from "./hooks";

/** Per-repo merge method and "Append handoff to file" setting. */
export function MergeSettings({ repoId }: { repoId: number }) {
  const view = useRepoMergeSettings(repoId);
  const save = useSaveRepoMergeSettings(repoId);
  const prWatch = useSetPrWatch(repoId);
  // Unsaved edits, or null to show what is saved; a refetch (window focus)
  // never overwrites what you are typing.
  type Form = { method: MergeMethod; enabled: boolean; path: string };
  const [draft, setDraft] = useState<Form | null>(null);
  const s = view.data?.settings;
  const shownPath = s ? s.handoffPath || view.data?.suggestedPath || "" : "";
  const saved: Form = { method: s?.mergeMethod ?? "squash", enabled: s?.handoffEnabled ?? false, path: shownPath };
  const { method, enabled, path } = draft ?? saved;
  const edit = (patch: Partial<Form>) => setDraft({ method, enabled, path, ...patch });
  const setMethod = (m: MergeMethod) => edit({ method: m });
  const setEnabled = (e: boolean) => edit({ enabled: e });
  const setPath = (p: string) => edit({ path: p });
  const dirty = !!s && (s.mergeMethod !== method || s.handoffEnabled !== enabled || shownPath !== path.trim());

  return (
    <div className="space-y-3 rounded-lg border bg-card p-4 text-[12.5px]">
      <div className="flex flex-wrap items-end gap-6">
        <label className="block">
          <span className="micro-label mb-1 block">Merge method</span>
          <Select value={method} onValueChange={(v) => setMethod(v as MergeMethod)}>
            <SelectTrigger className="w-48"><SelectValue /></SelectTrigger>
            <SelectContent>{MERGE_METHODS.map((m) => <SelectItem key={m.id} value={m.id}>{m.label}</SelectItem>)}</SelectContent>
          </Select>
        </label>
        <label className="flex items-center gap-2 pb-1.5">
          <Switch checked={enabled} onCheckedChange={setEnabled} />
          Append handoff to file
        </label>
        <label className="block min-w-[220px] flex-1">
          <span className="micro-label mb-1 block">Handoff file</span>
          <Input value={path} onChange={(e) => setPath(e.target.value)} placeholder="masterinfo.md" className="font-mono text-[12px]" disabled={!enabled} />
        </label>
        <Button size="sm" disabled={!dirty || save.isPending} onClick={() => save.mutate({ mergeMethod: method, handoffEnabled: enabled, handoffPath: path.trim() }, { onSuccess: () => setDraft(null) })}>
          Save
        </Button>
      </div>
      <p className="text-[11.5px] text-muted-foreground">
        When this is on, each agent in this repository is asked to add its own entry to the file, newest first and in the
        format of the existing entries, as part of the same commit. Dossier never writes into the repository itself; it
        keeps its own copy of every handoff below.
      </p>
      <label className="flex items-start gap-2 border-t pt-3">
        <Switch
          checked={view.data?.prWatch ?? true}
          disabled={!view.data || prWatch.isPending}
          onCheckedChange={(on) => prWatch.mutate(on)}
          className="mt-0.5"
        />
        <span>
          Wake threads on review feedback and conflicts
          <span className="mt-0.5 block text-[11.5px] text-muted-foreground">
            When a thread's pull request gets a review asking for changes, a written review or comment, or a merge conflict,
            Dossier sends it to the thread's agent as a follow-up. Comments from bots are left out.
          </span>
        </span>
      </label>
    </div>
  );
}
