import { Outlet } from "react-router";
import { PageTree } from "../components/PageTree";
import { SearchDialog } from "../components/SearchDialog";

/** Notes area: page tree on the left, the routed view on the right. */
export function NotesLayout() {
  return (
    <div className="flex h-full min-h-0">
      <PageTree />
      <div className="flex min-w-0 flex-1">
        <Outlet />
      </div>
      <SearchDialog />
    </div>
  );
}
