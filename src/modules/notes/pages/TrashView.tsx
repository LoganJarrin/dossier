import { Link } from "react-router";
import { FileText } from "lucide-react";
import { toast } from "sonner";
import { PageHeader } from "@/components/dossier/PageHeader";
import { Button } from "@/components/ui/button";
import { errorMessage } from "@/lib/ipc";
import { useTrash, useTreeMutations } from "../api";
import { ConfirmButton } from "../components/ConfirmButton";

import { displayTitle } from "../tree";
import { timeAgo } from "@/lib/format";

export function TrashView() {
  const { data, isLoading } = useTrash();
  const m = useTreeMutations();
  const fail = (e: unknown) => toast.error(errorMessage(e));
  const items = data ?? [];

  return (
    <div className="flex min-w-0 flex-1 flex-col">
      <PageHeader
        title="Trash"
        description="Pages stay here until you delete them forever."
        actions={
          items.length > 0 && (
            <ConfirmButton
              size="sm"
              message={`Delete ${items.length} page${items.length === 1 ? "" : "s"} forever? This cannot be undone.`}
              confirmLabel="Empty trash"
              onConfirm={() => m.emptyTrash.mutate(undefined, { onError: fail })}
            >
              Empty trash
            </ConfirmButton>
          )
        }
      />
      <div className="mx-auto w-full max-w-[760px] p-6">
        {isLoading ? (
          <p className="text-[13px] text-muted-foreground">Loading…</p>
        ) : items.length === 0 ? (
          <p className="text-[13px] text-muted-foreground">The trash is empty.</p>
        ) : (
          <ul className="divide-y rounded-lg border">
            {items.map((p) => (
              <li key={p.id} className="flex items-center gap-3 px-3 py-2">
                {p.icon ?? <FileText className="size-3.5 opacity-70" />}
                <Link to={`/notes/${p.id}`} className="truncate text-[13px] hover:underline">
                  {displayTitle(p)}
                </Link>
                <span className="text-[11.5px] text-muted-foreground">
                  deleted {p.deletedAt ? timeAgo(p.deletedAt) : ""}
                </span>
                <div className="ml-auto flex gap-1.5">
                  <Button size="xs" variant="outline" onClick={() => m.restore.mutate(p.id, { onError: fail })}>
                    Restore
                  </Button>
                  <ConfirmButton
                    variant="ghost"
                    message="Delete this page and its sub-pages forever?"
                    onConfirm={() => m.purge.mutate(p.id, { onError: fail })}
                  >
                    Delete
                  </ConfirmButton>
                </div>
              </li>
            ))}
          </ul>
        )}
      </div>
    </div>
  );
}
