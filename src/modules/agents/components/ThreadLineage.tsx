import { Link } from "react-router";
import { GitFork, MessageCircleQuestion } from "lucide-react";
import type { Thread } from "../api";

/** "Forked from <thread>" or "Side chat of <thread>" under a thread's header, linking back. */
export function ThreadLineage({ thread, forkedFromTitle, sideOfTitle }: { thread: Thread; forkedFromTitle: string | null; sideOfTitle: string | null }) {
  const link = thread.sideOfThreadId
    ? { id: thread.sideOfThreadId, label: "Side chat of", title: sideOfTitle, Icon: MessageCircleQuestion }
    : thread.forkedFromThreadId
      ? { id: thread.forkedFromThreadId, label: "Forked from", title: forkedFromTitle, Icon: GitFork }
      : null;
  if (!link) return null;
  return (
    <div className="border-b px-6 py-1.5 text-[12px] text-muted-foreground">
      <span className="inline-flex items-center gap-1.5">
        <link.Icon className="size-3.5" />
        {link.label}{" "}
        <Link to={`/agents/${link.id}`} className="font-medium text-foreground underline-offset-2 hover:underline">
          {link.title ?? "a thread that no longer exists"}
        </Link>
      </span>
    </div>
  );
}
