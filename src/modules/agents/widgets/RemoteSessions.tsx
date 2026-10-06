import { Cloud, RefreshCw } from "lucide-react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { Empty, Widget } from "@/components/dossier/Widget";
import { cn } from "@/lib/utils";
import { api } from "../api";
import { shortPath } from "../format";
import { keys, useRemoteSessions } from "../hooks";
import { RepoAvatar } from "../components/StatusDot";
import { timeAgo } from "@/lib/format";

const stateColor: Record<string, string> = {
  needs_you: "bg-needs",
  active: "bg-running",
  idle: "bg-done",
  pr_open: "bg-done",
  ended: "bg-faint",
  branch: "bg-faint",
};

export function RemoteSessionsWidget() {
  const sessions = useRemoteSessions();
  const qc = useQueryClient();
  const refresh = useMutation({ mutationFn: api.remoteRefresh, onSuccess: () => qc.invalidateQueries({ queryKey: keys.remote }) });
  const list = (sessions.data ?? []).filter((s) => s.state !== "ended").slice(0, 8);
  return (
    <Widget
      title="From claude.ai"
      icon={Cloud}
      count={list.length}
      action={
        <button onClick={() => refresh.mutate()} className="text-muted-foreground hover:text-foreground" title="Refresh">
          <RefreshCw className={cn("size-3.5", refresh.isPending && "animate-spin")} />
        </button>
      }
    >
      {list.length === 0 ? (
        <Empty>Sessions started from claude.ai or the mobile app appear here once hooks are installed.</Empty>
      ) : (
        <ul className="divide-y">
          {list.map((s) => (
            <li key={s.id}>
              <button
                onClick={() => s.url && openUrl(s.url)}
                className="flex w-full items-center gap-2.5 py-1.5 text-left text-[12.5px]"
              >
                <span className={cn("inline-block size-2 shrink-0 rounded-full", stateColor[s.state] ?? "bg-faint")} />
                {s.repoName && <RepoAvatar name={s.repoName} size={12} />}
                <span className="truncate">{s.title ?? s.branch ?? (s.cwd ? shortPath(s.cwd) : s.sessionId.slice(0, 8))}</span>
                <span className="ml-auto shrink-0 font-mono text-[11px] text-muted-foreground">{s.source} · {timeAgo(s.updatedAt)}</span>
              </button>
              {s.lastMessage && <p className="truncate pb-1 pl-5 text-[11.5px] text-muted-foreground">{s.lastMessage}</p>}
            </li>
          ))}
        </ul>
      )}
    </Widget>
  );
}
