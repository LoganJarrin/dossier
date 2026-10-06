import { Link } from "react-router";
import { FileText } from "lucide-react";
import type { PageMeta } from "../api";

import { displayTitle } from "../tree";
import { timeAgo } from "@/lib/format";

export function RecentPagesList({ pages }: { pages: PageMeta[] }) {
  return (
    <ul className="-mx-1.5">
      {pages.map((p) => (
        <li key={p.id}>
          <Link
            to={`/notes/${p.id}`}
            className="flex h-8 items-center gap-2 rounded-md px-1.5 text-[13px] text-foreground/85 hover:bg-muted"
          >
            {p.icon ? <span className="w-4 text-center">{p.icon}</span> : <FileText className="size-3.5 opacity-70" />}
            <span className="truncate">{displayTitle(p)}</span>
            <span className="ml-auto shrink-0 text-[11.5px] text-muted-foreground tabular">
              {timeAgo(p.updatedAt)}
            </span>
          </Link>
        </li>
      ))}
    </ul>
  );
}
