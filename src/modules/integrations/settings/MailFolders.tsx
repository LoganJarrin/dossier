import { useState, type ReactNode } from "react";
import { ArrowRight, Plus, Trash2, X } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { useCreateFolder, useDeleteFolder, useDeleteRule, useMailConfig, useSetRule, useSetSchoolDomains, type MailConfig } from "../mail/api";

function Part({ label, hint, children }: { label: string; hint: string; children: ReactNode }) {
  return (
    <div className="space-y-2">
      <div>
        <h4 className="micro-label">{label}</h4>
        <p className="mt-1 text-[12.5px] leading-relaxed text-muted-foreground">{hint}</p>
      </div>
      {children}
    </div>
  );
}

function SchoolDomains({ config }: { config: MailConfig }) {
  const save = useSetSchoolDomains();
  const [draft, setDraft] = useState("");
  const add = () => {
    const d = draft.trim();
    // One change at a time: each builds on the saved list, so a second one
    // started mid-save would drop the first.
    if (!d || save.isPending) return;
    save.mutate([...config.schoolDomains, d], { onSuccess: () => setDraft("") });
  };
  const detectedOnly = config.detectedSchoolDomains.filter((d) => !config.schoolDomains.includes(d));
  return (
    <Part
      label="School domains"
      hint="Teachers writing from these domains land in Important, and bulk mail from them lands in School. Domains from your school calendar and education accounts are picked up automatically."
    >
      <div className="flex flex-wrap gap-1.5">
        {config.schoolDomains.map((d) => (
          <span key={d} className="flex items-center gap-1 rounded-md border px-2 py-0.5 font-mono text-[12px]">
            {d}
            <button
              type="button"
              aria-label={`Remove ${d}`}
              disabled={save.isPending}
              onClick={() => save.mutate(config.schoolDomains.filter((x) => x !== d))}
              className="text-faint hover:text-foreground"
            >
              <X className="size-3" />
            </button>
          </span>
        ))}
        {detectedOnly.map((d) => (
          <span key={d} className="rounded-md border border-dashed px-2 py-0.5 font-mono text-[12px] text-muted-foreground">
            {d} <span className="font-sans text-faint">· detected</span>
          </span>
        ))}
      </div>
      <div className="flex gap-2">
        <Input
          value={draft}
          onChange={(e) => setDraft(e.target.value)}
          onKeyDown={(e) => e.key === "Enter" && add()}
          placeholder="school.org"
          className="h-8 w-56 font-mono text-[12.5px]"
        />
        <Button size="sm" variant="outline" onClick={add} disabled={save.isPending || !draft.trim()}>
          Add domain
        </Button>
      </div>
    </Part>
  );
}

function CustomFolders({ config }: { config: MailConfig }) {
  const create = useCreateFolder();
  const remove = useDeleteFolder();
  const [name, setName] = useState("");
  const custom = config.folders.filter((f) => !f.builtin);
  const submit = () => name.trim() && create.mutate(name.trim(), { onSuccess: () => setName("") });
  return (
    <Part label="Custom folders" hint="Custom folders appear under Important in the folder rail and fill through rules.">
      {custom.length > 0 && (
        <ul className="divide-y rounded-md border text-[12.5px]">
          {custom.map((f) => (
            <li key={f.id} className="flex items-center gap-2 px-3 py-1.5">
              <span className="min-w-0 flex-1 truncate">{f.name}</span>
              <Button
                size="icon-xs"
                variant="ghost"
                aria-label={`Delete ${f.name}`}
                disabled={remove.isPending}
                onClick={() => remove.mutate(f.id)}
              >
                <Trash2 />
              </Button>
            </li>
          ))}
        </ul>
      )}
      <div className="flex gap-2">
        <Input
          value={name}
          onChange={(e) => setName(e.target.value)}
          onKeyDown={(e) => e.key === "Enter" && submit()}
          placeholder="Folder name"
          maxLength={40}
          className="h-8 w-56 text-[12.5px]"
        />
        <Button size="sm" variant="outline" onClick={submit} disabled={create.isPending || !name.trim()}>
          <Plus /> New folder
        </Button>
      </div>
    </Part>
  );
}

function Rules({ config }: { config: MailConfig }) {
  const set = useSetRule();
  const remove = useDeleteRule();
  const [pattern, setPattern] = useState("");
  const [folder, setFolder] = useState("important");
  const name = (id: string) => config.folders.find((f) => f.id === id)?.name ?? id;
  const submit = () =>
    pattern.trim() && set.mutate({ pattern: pattern.trim(), folder }, { onSuccess: () => setPattern("") });
  return (
    <Part
      label="Rules"
      hint="A rule sends mail from one address, or from a whole domain and its subdomains, to a folder. Rules beat the built-in sorting, and an exact address beats a domain."
    >
      {config.rules.length > 0 && (
        <ul className="divide-y rounded-md border text-[12.5px]">
          {config.rules.map((r) => (
            <li key={r.id} className="grid grid-cols-[minmax(0,1fr)_auto_minmax(0,1fr)_auto] items-center gap-2 px-3 py-1.5">
              <span className="truncate font-mono text-[12px]">{r.pattern}</span>
              <ArrowRight className="size-3.5 text-faint" />
              <span className="truncate">{name(r.folder)}</span>
              <Button
                size="icon-xs"
                variant="ghost"
                aria-label={`Remove rule for ${r.pattern}`}
                disabled={remove.isPending}
                onClick={() => remove.mutate(r.id)}
              >
                <Trash2 />
              </Button>
            </li>
          ))}
        </ul>
      )}
      <div className="flex flex-wrap gap-2">
        <Input
          value={pattern}
          onChange={(e) => setPattern(e.target.value)}
          onKeyDown={(e) => e.key === "Enter" && submit()}
          placeholder="jane@example.com or example.com"
          className="h-8 min-w-56 flex-1 font-mono text-[12.5px]"
        />
        <Select value={folder} onValueChange={setFolder}>
          <SelectTrigger size="sm" className="w-48">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            {config.folders.map((f) => (
              <SelectItem key={f.id} value={f.id}>
                {f.name}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
        <Button size="sm" onClick={submit} disabled={set.isPending || !pattern.trim()}>
          Add rule
        </Button>
      </div>
    </Part>
  );
}

/** Settings → Mail folders: school domains, custom folders and sender rules. */
export function MailFolders() {
  const config = useMailConfig();
  if (!config.data) {
    return <p className="text-[12.5px] text-muted-foreground">{config.isError ? "Mail settings could not be loaded." : "Loading…"}</p>;
  }
  return (
    <div className="space-y-6">
      <SchoolDomains config={config.data} />
      <CustomFolders config={config.data} />
      <Rules config={config.data} />
    </div>
  );
}
