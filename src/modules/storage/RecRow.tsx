import { useState } from "react";
import { ChevronRight, Copy, FolderOpen, Sparkles } from "lucide-react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { errorMessage } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { storageApi, type Recommendation } from "./api";
import { isRunnable } from "./cleanText";
import { lastUsed, tilde } from "./format";
import { formatBytes } from "@/lib/format";

const MAX_PATHS = 12;

async function copy(text: string, what: string) {
  try {
    await navigator.clipboard.writeText(text);
    toast.success(`${what} copied`);
  } catch (e) {
    toast.error(errorMessage(e));
  }
}

function reveal(path: string) {
  storageApi.reveal(path).catch((e) => toast.error(errorMessage(e)));
}

function summaryPath(r: Recommendation, home: string): string {
  const first = tilde(r.paths[0] ?? "", home);
  return r.paths.length > 1 ? `${first} and ${r.paths.length - 1} more` : first;
}

function cleanLabel(r: Recommendation): string {
  if (r.action === "command") return "Run cleanup";
  if (r.action === "worktree") return "Remove worktrees";
  if (r.action === "delete") return "Delete";
  return "Move to Trash";
}

function Details({ r, home, busy, onClean }: { r: Recommendation; home: string; busy: boolean; onClean: () => void }) {
  return (
    <div className="space-y-2.5 pb-3 pl-9 pr-3 text-[12.5px]">
      <p className="leading-5 text-foreground/85">{r.why}</p>
      <p className="leading-5 text-muted-foreground">
        <span className="text-foreground/80">When to clean:</span> {r.when}
      </p>
      <div className="relative">
        <pre className="selectable overflow-x-auto rounded-md border bg-background/60 px-2.5 py-2 pr-9 font-mono text-[11px] leading-5 whitespace-pre text-muted-foreground">
          {r.command}
        </pre>
        <Button size="icon-xs" variant="ghost" className="absolute top-1.5 right-1.5" title="Copy command" onClick={() => copy(r.command, "Command")}>
          <Copy />
        </Button>
      </div>
      {r.paths.length > 1 && (
        <ul className="space-y-0.5 font-mono text-[11px] text-muted-foreground">
          {r.paths.slice(0, MAX_PATHS).map((p) => (
            <li key={p} className="flex items-center gap-1.5">
              <span className="truncate">{tilde(p, home)}</span>
              <button type="button" title="Reveal in Finder" onClick={() => reveal(p)} className="shrink-0 text-faint hover:text-foreground">
                <FolderOpen className="size-3" />
              </button>
            </li>
          ))}
          {r.paths.length > MAX_PATHS && <li>and {r.paths.length - MAX_PATHS} more</li>}
        </ul>
      )}
      {r.manualPaths.length > 0 && (
        <p className="leading-5 text-muted-foreground">
          {r.action === "manual" ? "Dossier leaves this for you to clean up by hand" : `Dossier leaves ${tilde(r.manualPaths[0], home)} for you`}
          ; the command above has the steps.
        </p>
      )}
      <div className="flex flex-wrap gap-2">
        <Button size="xs" variant="outline" onClick={() => reveal(r.paths[0])}>
          <FolderOpen /> Reveal in Finder
        </Button>
        {isRunnable(r) && (
          <Button size="xs" disabled={busy} onClick={onClean}>
            <Sparkles /> {cleanLabel(r)}
          </Button>
        )}
      </div>
    </div>
  );
}

/** One recommendation: checkbox, title, path, size, last used, and details. */
export function RecRow({
  r,
  home,
  checked,
  busy,
  onCheck,
  onClean,
}: {
  r: Recommendation;
  home: string;
  checked: boolean;
  busy: boolean;
  onCheck: (on: boolean) => void;
  onClean: () => void;
}) {
  const [open, setOpen] = useState(false);
  return (
    <li className="border-b border-hairline last:border-b-0">
      <div className="flex items-center gap-3 px-3 py-2.5">
        <Checkbox checked={checked} onCheckedChange={(v) => onCheck(v === true)} aria-label={`Select ${r.title}`} />
        <button type="button" onClick={() => setOpen((o) => !o)} className="flex min-w-0 flex-1 items-center gap-3 text-left">
          <span className="min-w-0 flex-1">
            <span className="flex items-center gap-1.5">
              <span className="truncate text-[13px]">{r.title}</span>
              {!isRunnable(r) && (
                <span className="shrink-0 rounded-full border px-1.5 py-px text-[10.5px] text-muted-foreground">Manual</span>
              )}
            </span>
            <span className="block truncate font-mono text-[11px] text-muted-foreground">{summaryPath(r, home)}</span>
          </span>
          <span className="shrink-0 text-right">
            <span className="block font-mono text-[12.5px] tabular">
              {r.partial ? "≤ " : ""}
              {formatBytes(r.bytes)}
            </span>
            <span className="block text-[10.5px] text-muted-foreground">{lastUsed(r.lastUsed)}</span>
          </span>
          <ChevronRight className={cn("size-3.5 shrink-0 text-faint transition-transform", open && "rotate-90")} />
        </button>
      </div>
      {open && <Details r={r} home={home} busy={busy} onClean={onClean} />}
    </li>
  );
}
