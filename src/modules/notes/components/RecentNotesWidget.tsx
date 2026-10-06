import { Link } from "react-router";
import { CalendarDays, NotebookPen } from "lucide-react";
import { Empty, Widget } from "@/components/dossier/Widget";
import { Button } from "@/components/ui/button";
import { useTree } from "../api";
import { recentPages } from "../tree";
import { RecentPagesList } from "./RecentPagesList";

/** Home card: the six most recently edited pages and a jump to today's note. */
export function RecentNotesWidget() {
  const { data, isLoading } = useTree();
  const recent = recentPages(data, 6);
  return (
    <Widget
      title="Recent notes"
      icon={NotebookPen}
      action={
        <Button asChild size="xs" variant="ghost">
          <Link to="/notes/today">
            <CalendarDays /> Today's note
          </Link>
        </Button>
      }
    >
      {isLoading ? (
        <Empty>Loading…</Empty>
      ) : recent.length ? (
        <RecentPagesList pages={recent} />
      ) : (
        <Empty>No notes yet.</Empty>
      )}
    </Widget>
  );
}
