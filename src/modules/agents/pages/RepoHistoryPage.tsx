import { useState } from "react";
import { Link, useParams } from "react-router";
import { openUrl } from "@tauri-apps/plugin-opener";
import { ChevronRight, Copy } from "lucide-react";
import { toast } from "sonner";
import { PageHeader } from "@/components/dossier/PageHeader";
import { Button } from "@/components/ui/button";
import { errorMessage } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { MODELS } from "../api";

import { useRepos } from "../hooks";
import { RepoAvatar, StatusIcon } from "../components/StatusDot";
import type { Handoff } from "../merge/api";
import { useHandoffs } from "../merge/hooks";
import { MergeSettings } from "../merge/MergeSettings";
import { plural } from "@/lib/format";

const modelLabel = (m: string) => MODELS.find((x) => x.id === m)?.label ?? m;

async function copyMarkdown(h: Handoff) {
  try {
    await navigator.clipboard.writeText(h.markdown);
    toast.success("Handoff copied as Markdown");
  } catch (e) {
    toast.error(errorMessage(e));
  }
}

function HandoffRow({ h }: { h: Handoff }) {
  const [open, setOpen] = useState(false);
  return (
    <li className="border-b border-hairline py-3">
      <div className="flex items-center gap-2 text-[12.5px]">
        <button onClick={() => setOpen((o) => !o)} className="flex min-w-0 flex-1 items-center gap-2 text-left">
          <ChevronRight className={cn("size-3 shrink-0 text-faint transition-transform", open && "rotate-90")} />
          <StatusIcon state={h.state} />
          <span className="shrink-0 font-mono text-[11.5px] text-muted-foreground tabular">{h.day}</span>
          <span className="truncate">{h.threadTitle}</span>
        </button>
        <span className="shrink-0 font-mono text-[11px] text-muted-foreground tabular">
          {modelLabel(h.model)} · {plural(h.files.length, "file")} · <span className="text-done">+{h.insertions}</span>{" "}
          <span className="text-failed">−{h.deletions}</span> · {plural(h.commits.length, "commit")}
        </span>
        {h.prUrl && (
          <button onClick={() => openUrl(h.prUrl as string)} className="shrink-0 font-mono text-[11px] text-running hover:underline">
            #{h.prNumber}
          </button>
        )}
        <Link to={`/agents/${h.threadId}`} className="shrink-0 text-[11.5px] text-muted-foreground hover:text-foreground">Thread</Link>
        <Button size="icon-xs" variant="ghost" title="Copy as Markdown" onClick={() => copyMarkdown(h)}><Copy /></Button>
      </div>
      {open && (
        <div className="mt-2 space-y-3 pl-5">
          <p className="selectable rounded-md border bg-card/40 px-3 py-2 text-[12px] whitespace-pre-wrap text-muted-foreground">{h.prompt}</p>
          <p className="selectable max-w-[760px] text-[13px] leading-6 whitespace-pre-wrap">{h.summary || "No final summary."}</p>
          {h.commits.length > 0 && (
            <ul className="font-mono text-[11.5px]">
              {h.commits.map((c) => <li key={c.sha}><span className="text-faint">{c.sha}</span> {c.subject}</li>)}
            </ul>
          )}
          {h.files.length > 0 && (
            <ul className="font-mono text-[11px] text-muted-foreground">
              {h.files.slice(0, 40).map((f) => (
                <li key={f.path}>{f.path} {f.insertions === null ? "(binary)" : `+${f.insertions} −${f.deletions}`}</li>
              ))}
            </ul>
          )}
        </div>
      )}
    </li>
  );
}

/** Per-repo History: every finished run's handoff, newest first, plus merge settings. */
export function RepoHistoryPage() {
  const repoId = Number(useParams().repoId ?? 0);
  const repos = useRepos();
  const repo = repos.data?.find((r) => r.id === repoId);
  const handoffs = useHandoffs(repoId);
  const list = handoffs.data ?? [];

  if (!repo) {
    return <div className="p-6 text-[13px] text-muted-foreground">{repos.isPending ? "Loading…" : "This repository is not registered."}</div>;
  }
  return (
    <div className="flex h-full flex-col">
      <PageHeader title={`${repo.name} history`} description={plural(list.length, "handoff")} actions={<RepoAvatar name={repo.name} size={18} />} />
      <div className="min-h-0 flex-1 overflow-y-auto">
        <div className="mx-auto max-w-[900px] space-y-5 px-6 py-5">
          <MergeSettings repoId={repo.id} />
          {handoffs.isError && <p className="text-[12.5px] text-failed">{errorMessage(handoffs.error)}</p>}
          <ul>
            {list.length === 0 && !handoffs.isPending && (
              <li className="py-6 text-[12.5px] text-muted-foreground">
                No finished runs yet. Each run that finishes in this repository adds a handoff here with its prompt, summary, files and commits.
              </li>
            )}
            {list.map((h) => <HandoffRow key={h.id} h={h} />)}
          </ul>
        </div>
      </div>
    </div>
  );
}
