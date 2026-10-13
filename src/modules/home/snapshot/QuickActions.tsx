import { useNavigate } from "react-router";
import { Bot, CalendarRange, ChevronRight, Dumbbell, GraduationCap, NotebookPen, SquarePen, type LucideIcon } from "lucide-react";
import { usePalette } from "@/app/CommandPalette";
import { GhostAction, SectionTitle } from "./parts";

type Action = { id: string; icon: LucideIcon; title: string; hint: string; run: () => void };

/** Shortcuts into existing routes; nothing here adds behaviour of its own. */
export function QuickActions({ onNewTask }: { onNewTask: () => void }) {
  const navigate = useNavigate();
  const openPalette = usePalette((s) => s.setOpen);
  const actions: Action[] = [
    { id: "tutor", icon: GraduationCap, title: "Log tutor session", hint: "Paste the summary block from Claude", run: () => navigate("/study?tutor=1") },
    { id: "set", icon: Dumbbell, title: "Log a set", hint: "Open today's training session", run: () => navigate("/training/today") },
    { id: "agent", icon: Bot, title: "New agent task", hint: "Write a prompt in the composer", run: onNewTask },
    { id: "note", icon: NotebookPen, title: "Quick note", hint: "Add to today's journal page", run: () => navigate("/notes/today") },
    { id: "week", icon: CalendarRange, title: "Open week review", hint: "Look back over this week", run: () => navigate("/week") },
  ];
  return (
    <section aria-label="Quick actions">
      <SectionTitle
        icon={SquarePen}
        title="Quick actions"
        actions={<GhostAction onClick={() => openPalette(true)}>View all</GhostAction>}
      />
      <div className="grid grid-cols-1 gap-2 md:grid-cols-2">
        {actions.map(({ id, icon: Icon, title, hint, run }) => (
          <button
            key={id}
            type="button"
            onClick={run}
            className="group flex min-w-0 items-center gap-3 rounded-lg border bg-card/60 px-3 py-2.5 text-left transition-colors hover:bg-card"
          >
            <span className="flex size-9 shrink-0 items-center justify-center rounded-md bg-muted text-foreground/85">
              <Icon className="size-4" />
            </span>
            <span className="min-w-0 flex-1">
              <span className="block truncate text-[13.5px]">{title}</span>
              <span className="block truncate text-[12.5px] text-muted-foreground">{hint}</span>
            </span>
            <ChevronRight className="size-4 shrink-0 text-muted-foreground transition-transform group-hover:translate-x-0.5" />
          </button>
        ))}
      </div>
    </section>
  );
}
