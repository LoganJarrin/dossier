import { useNavigate } from "react-router";
import { useQueryClient } from "@tanstack/react-query";
import { CalendarDays, Plus, Search } from "lucide-react";
import { toast } from "sonner";
import { PageHeader } from "@/components/dossier/PageHeader";
import { Empty, Widget } from "@/components/dossier/Widget";
import { Button } from "@/components/ui/button";
import { errorMessage } from "@/lib/ipc";
import { openDaily, useTree, useTreeMutations } from "../api";
import { RecentPagesList } from "../components/RecentPagesList";
import { useNotesUi } from "../store";
import { recentPages } from "../tree";

/** /notes with no page open: recent pages and quick actions. */
export function NotesHome() {
  const { data } = useTree();
  const m = useTreeMutations();
  const navigate = useNavigate();
  const qc = useQueryClient();
  const setSearchOpen = useNotesUi((s) => s.setSearchOpen);
  const fail = (e: unknown) => toast.error(errorMessage(e));
  const recent = recentPages(data, 12);

  return (
    <div className="flex min-w-0 flex-1 flex-col">
      <PageHeader
        title="Notes"
        description="Pages, a daily journal, and notes linked to agent threads."
        actions={
          <>
            <Button size="sm" variant="ghost" onClick={() => setSearchOpen(true)}>
              <Search /> Search
            </Button>
            <Button
              size="sm"
              variant="outline"
              onClick={() => openDaily(qc).then((id) => navigate(`/notes/${id}`)).catch(fail)}
            >
              <CalendarDays /> Today
            </Button>
            <Button
              size="sm"
              onClick={() => m.create.mutate({}, { onSuccess: (p) => navigate(`/notes/${p.id}`), onError: fail })}
            >
              <Plus /> New page
            </Button>
          </>
        }
      />
      <div className="mx-auto w-full max-w-[760px] p-6">
        <Widget title="Recently edited" count={recent.length || undefined}>
          {recent.length ? (
            <RecentPagesList pages={recent} />
          ) : (
            <Empty>No pages yet. Start one with New page, or open today's journal entry.</Empty>
          )}
        </Widget>
      </div>
    </div>
  );
}
