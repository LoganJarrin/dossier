import { useState } from "react";
import { Plus, X } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import type { Repo } from "../api";
import { RepoPicker } from "./RepoPicker";

/**
 * Sentry or Vercel project name → repository, edited as rows. Most emails
 * need no row: Dossier reads each repository for the projects it declares.
 */
export function ProjectMap({
  kind,
  value,
  repos,
  onChange,
}: {
  kind: "sentry" | "vercel";
  value: Record<string, number>;
  repos: Repo[];
  onChange: (next: Record<string, number>) => void;
}) {
  const [project, setProject] = useState("");
  const [repoId, setRepoId] = useState<number | null>(null);
  const entries = Object.entries(value).sort(([a], [b]) => a.localeCompare(b));
  const add = () => {
    const name = project.trim().toLowerCase();
    if (!name || repoId === null) return;
    onChange({ ...value, [name]: repoId });
    setProject("");
  };
  return (
    <div className="space-y-1.5">
      <span className="micro-label block">{kind === "sentry" ? "Sentry" : "Vercel"} project → repository</span>
      {entries.length === 0 && (
        <p className="text-[11.5px] text-muted-foreground">
          Each email goes to the repository whose code is set up for the project it names, picking the most recently
          active one when several are. Add a row only to override that; the default repository is used when no project matches.
        </p>
      )}
      <ul className="space-y-1">
        {entries.map(([name, id]) => (
          <li key={name} className="flex items-center gap-2 text-[12.5px]">
            <span className="w-40 truncate font-mono text-[12px]">{name}</span>
            <RepoPicker repos={repos} value={id} onChange={(next) => next !== null && onChange({ ...value, [name]: next })} />
            <Button
              size="icon-sm"
              variant="ghost"
              aria-label={`Remove ${name}`}
              onClick={() => onChange(Object.fromEntries(entries.filter(([k]) => k !== name)))}
            >
              <X />
            </Button>
          </li>
        ))}
      </ul>
      <div className="flex items-center gap-2">
        <Input
          value={project}
          onChange={(e) => setProject(e.target.value)}
          placeholder="project-name"
          className="h-7 w-40 font-mono text-[12px]"
        />
        <RepoPicker repos={repos} value={repoId} onChange={setRepoId} />
        <Button size="sm" variant="ghost" disabled={!project.trim() || repoId === null} onClick={add}>
          <Plus /> Map
        </Button>
      </div>
    </div>
  );
}
