import { lazy } from "react";
import { Lazy } from "@/app/Lazy";
import { NotebookPen } from "lucide-react";
import type { DossierModule } from "@/app/types";
import { RecentNotesWidget } from "./components/RecentNotesWidget";
import { useNotesUi } from "./store";

const NotesLayout = lazy(() => import("./pages/NotesLayout").then((m) => ({ default: m.NotesLayout })));
const NotesHome = lazy(() => import("./pages/NotesHome").then((m) => ({ default: m.NotesHome })));
const CommentsInbox = lazy(() => import("./pages/CommentsInbox").then((m) => ({ default: m.CommentsInbox })));
const TrashView = lazy(() => import("./pages/TrashView").then((m) => ({ default: m.TrashView })));
const NewPageRoute = lazy(() => import("./pages/ActionRoutes").then((m) => ({ default: m.NewPageRoute })));
const TodayRoute = lazy(() => import("./pages/ActionRoutes").then((m) => ({ default: m.TodayRoute })));
const PageView = lazy(() => import("./pages/PageView").then((m) => ({ default: m.PageView })));

export const notesModule: DossierModule = {
  id: "notes",
  routes: [
    {
      path: "notes",
      element: <Lazy><NotesLayout /></Lazy>,
      children: [
        { index: true, element: <Lazy><NotesHome /></Lazy> },
        { path: "comments", element: <Lazy><CommentsInbox /></Lazy> },
        { path: "trash", element: <Lazy><TrashView /></Lazy> },
        { path: "new", element: <Lazy><NewPageRoute /></Lazy> },
        { path: "today", element: <Lazy><TodayRoute /></Lazy> },
        { path: ":pageId", element: <Lazy><PageView /></Lazy> },
      ],
    },
  ],
  nav: [{ to: "/notes", label: "Notes", icon: NotebookPen, order: 20 }],
  widgets: [{ id: "notes.recent", span: 1, order: 20, Component: RecentNotesWidget }],
  commands: [
    {
      id: "notes.new",
      label: "New page",
      group: "Notes",
      keywords: ["note", "page", "create", "write"],
      run: ({ navigate }) => navigate("/notes/new"),
    },
    {
      id: "notes.today",
      label: "Open today's note",
      group: "Notes",
      keywords: ["daily", "journal", "today"],
      run: ({ navigate }) => navigate("/notes/today"),
    },
    {
      id: "notes.search",
      label: "Search notes",
      group: "Notes",
      keywords: ["find", "notes", "pages"],
      run: ({ navigate }) => {
        navigate("/notes");
        useNotesUi.getState().setSearchOpen(true);
      },
    },
  ],
};
