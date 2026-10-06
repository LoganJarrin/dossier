import { Link } from "react-router";
import { Activity } from "lucide-react";
import { Empty, Widget } from "@/components/dossier/Widget";
import { useThreads } from "../hooks";
import { RepoAvatar, StatusIcon } from "../components/StatusDot";
import { isActive } from "../format";
import { timeAgo } from "@/lib/format";

export function WorkingNowWidget() {
  const threads = useThreads();
  const live = (threads.data ?? []).filter((t) => isActive(t.state));
  return (
    <Widget title="Working now" icon={Activity} count={live.length} action={<Link to="/agents" className="text-[11.5px] text-muted-foreground hover:text-foreground">All</Link>}>
      {live.length === 0 ? (
        <Empty>No agents are running. Describe a task above to start one.</Empty>
      ) : (
        <ul className="divide-y">
          {live.slice(0, 6).map((t) => (
            <li key={t.id}>
              <Link to={`/agents/${t.id}`} className="flex items-center gap-2.5 py-1.5 text-[12.5px] hover:text-foreground">
                <StatusIcon state={t.state} />
                <span className="truncate">{t.title}</span>
                <span className="ml-auto flex shrink-0 items-center gap-1.5 font-mono text-[11px] text-muted-foreground">
                  <RepoAvatar name={t.repoName} size={10} />
                  {t.branch.replace(/^dossier\//, "")} · {timeAgo(t.updatedAt)}
                </span>
              </Link>
            </li>
          ))}
        </ul>
      )}
    </Widget>
  );
}
