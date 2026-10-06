import { useRef, useState } from "react";
import { FolderOpen, Loader2 } from "lucide-react";
import { open as pickFolder } from "@tauri-apps/plugin-dialog";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { Textarea } from "@/components/ui/textarea";
import { errorMessage } from "@/lib/ipc";
import { api, type Repo, type RepoInput } from "../api";

interface Props {
  initial?: Repo;
  onSubmit: (input: RepoInput) => void;
  onCancel: () => void;
  pending?: boolean;
}

function Field({ label, children, hint }: { label: string; children: React.ReactNode; hint?: string }) {
  return (
    <label className="block">
      <span className="micro-label mb-1 block">{label}</span>
      {children}
      {hint && <span className="mt-1 block text-[11.5px] text-muted-foreground">{hint}</span>}
    </label>
  );
}

/** Add / edit one repository. Browse uses the native folder picker. */
export function RepoForm({ initial, onSubmit, onCancel, pending }: Props) {
  const [form, setForm] = useState<RepoInput>({
    name: initial?.name ?? "",
    path: initial?.path ?? "",
    remote: initial?.remote ?? "",
    defaultBranch: initial?.defaultBranch ?? "",
    rules: initial?.rules ?? "",
    setupScript: initial?.setupScript ?? "",
    enabled: initial?.enabled ?? true,
    remoteControl: initial?.remoteControl ?? false,
  });
  const [scanning, setScanning] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const set = <K extends keyof RepoInput>(k: K, v: RepoInput[K]) => setForm((f) => ({ ...f, [k]: v }));

  // Only the newest scan may fill the form; an older one finishing late is dropped.
  const latestScan = useRef(0);
  const scan = async (path: string) => {
    if (!path.trim()) return;
    const n = ++latestScan.current;
    setScanning(true);
    setError(null);
    try {
      const s = await api.repoScan(path);
      if (n !== latestScan.current) return;
      setForm((f) => ({ ...f, path: s.path, name: f.name || s.name, remote: f.remote || s.remote || "", defaultBranch: f.defaultBranch || s.defaultBranch }));
    } catch (e) {
      if (n === latestScan.current) setError(errorMessage(e));
    } finally {
      if (n === latestScan.current) setScanning(false);
    }
  };
  const browse = async () => {
    const picked = await pickFolder({ directory: true, multiple: false, title: "Choose a git repository" });
    if (typeof picked === "string") { set("path", picked); void scan(picked); }
  };

  return (
    <form
      className="space-y-3 rounded-lg border bg-card p-4"
      onSubmit={(e) => { e.preventDefault(); onSubmit({ ...form, remote: form.remote || null, defaultBranch: form.defaultBranch || null }); }}
    >
      <div className="grid gap-3 sm:grid-cols-2">
        <Field label="Path">
          <div className="flex gap-1.5">
            <Input value={form.path} onChange={(e) => set("path", e.target.value)} onBlur={(e) => scan(e.target.value)} placeholder="~/project" className="font-mono text-[12px]" />
            <Button type="button" size="icon" variant="outline" onClick={browse} title="Browse">{scanning ? <Loader2 className="animate-spin" /> : <FolderOpen />}</Button>
          </div>
        </Field>
        <Field label="Name"><Input value={form.name} onChange={(e) => set("name", e.target.value)} placeholder="my-app" /></Field>
        <Field label="Remote (owner/name)"><Input value={form.remote ?? ""} onChange={(e) => set("remote", e.target.value)} placeholder="owner/name" className="font-mono text-[12px]" /></Field>
        <Field label="Default branch"><Input value={form.defaultBranch ?? ""} onChange={(e) => set("defaultBranch", e.target.value)} placeholder="main" className="font-mono text-[12px]" /></Field>
      </div>
      <Field label="Rules for agents" hint="Appended to every agent's system prompt for this repo, after the global rules.">
        <Textarea value={form.rules ?? ""} onChange={(e) => set("rules", e.target.value)} className="min-h-[72px] text-[12.5px]" placeholder="Never run xcodebuild; the owner starts every build." />
      </Field>
      <Field label="Setup script" hint="Runs with sh inside each new worktree (for example pnpm install).">
        <Textarea value={form.setupScript ?? ""} onChange={(e) => set("setupScript", e.target.value)} className="min-h-[44px] font-mono text-[12px]" placeholder="pnpm install --frozen-lockfile" />
      </Field>
      <div className="flex flex-wrap gap-6 text-[12.5px]">
        <label className="flex items-center gap-2"><Switch checked={!!form.enabled} onCheckedChange={(v) => set("enabled", v)} />Enabled</label>
        <label className="flex items-center gap-2" title="Runs claude remote-control in this repo so claude.ai and the mobile app can start sessions here.">
          <Switch checked={!!form.remoteControl} onCheckedChange={(v) => set("remoteControl", v)} />Reachable from claude.ai
        </label>
      </div>
      {error && <p className="text-[12px] text-failed">{error}</p>}
      <div className="flex gap-2">
        <Button type="submit" size="sm" disabled={pending || !form.name || !form.path}>{initial ? "Save" : "Add repository"}</Button>
        <Button type="button" size="sm" variant="ghost" onClick={onCancel}>Cancel</Button>
      </div>
    </form>
  );
}
