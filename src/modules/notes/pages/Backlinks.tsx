import { Link } from "react-router";
import { FileText } from "lucide-react";
import { useBacklinks } from "../api";
import { displayTitle } from "../tree";

/** Pages that mention this one as [[Title]]. */
export function Backlinks({ pageId }: { pageId: string }) {
  const { data } = useBacklinks(pageId);
  if (!data?.length) return null;
  return (
    <section className="mx-[54px] mt-14 border-t pt-4">
      <p className="micro-label mb-2">Linked from</p>
      <ul className="space-y-0.5">
        {data.map((p) => (
          <li key={p.id}>
            <Link
              to={`/notes/${p.id}`}
              className="flex h-7 items-center gap-2 rounded-md px-1.5 text-[13px] text-foreground/85 hover:bg-muted"
            >
              {p.icon ?? <FileText className="size-3.5 opacity-70" />}
              {displayTitle(p)}
            </Link>
          </li>
        ))}
      </ul>
    </section>
  );
}
