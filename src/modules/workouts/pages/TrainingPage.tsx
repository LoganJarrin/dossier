import { useEffect } from "react";
import { NavLink, Outlet } from "react-router";
import { ChevronLeft, ChevronRight } from "lucide-react";
import { PageHeader } from "@/components/dossier/PageHeader";
import { Button } from "@/components/ui/button";
import { today } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { useTraining } from "../store";
import { prettyDate } from "../format";
import { RestTimer } from "../components/RestTimer";

/** A tab: its path under /training and its label. */
export type TrainingTab = { to: string; label: string };

function isTyping(t: EventTarget | null): boolean {
  if (!(t instanceof HTMLElement)) return false;
  return t.isContentEditable || ["INPUT", "TEXTAREA", "SELECT"].includes(t.tagName);
}

/** `[` / `]` step the date, `t` jumps to today; ignored while typing. */
function useDateKeys() {
  const { step, goToday, roll } = useTraining();
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.metaKey || e.ctrlKey || e.altKey || isTyping(e.target)) return;
      if (e.key === "[") step(-1);
      else if (e.key === "]") step(1);
      else if (e.key === "t") goToday();
      else return;
      e.preventDefault();
    };
    window.addEventListener("keydown", onKey);
    const id = window.setInterval(roll, 60_000);
    window.addEventListener("focus", roll);
    return () => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("focus", roll);
      window.clearInterval(id);
    };
  }, [step, goToday, roll]);
}

function DateStepper() {
  const { date, step, goToday } = useTraining();
  const isToday = date === today();
  return (
    <div className="flex items-center gap-1">
      <Button variant="ghost" size="icon-sm" onClick={() => step(-1)} aria-label="Previous day ([)">
        <ChevronLeft />
      </Button>
      <span className="min-w-[96px] text-center font-mono text-[12.5px] tabular">{prettyDate(date)}</span>
      <Button variant="ghost" size="icon-sm" onClick={() => step(1)} aria-label="Next day (])">
        <ChevronRight />
      </Button>
      <Button variant="outline" size="sm" disabled={isToday} onClick={goToday}>
        Today
      </Button>
    </div>
  );
}

export function TrainingPage({ tabs }: { tabs: readonly TrainingTab[] }) {
  useDateKeys();
  return (
    <div className="flex min-h-full flex-col">
      <PageHeader
        title="Training"
        description="Lifts, diet, bodyweight and consistency."
        actions={
          <>
            <RestTimer />
            <DateStepper />
          </>
        }
      />
      <nav className="flex gap-0.5 overflow-x-auto border-b px-4">
        {tabs.map((t) => (
          <NavLink
            key={t.to}
            to={`/training/${t.to}`}
            className={({ isActive }) =>
              cn(
                "-mb-px border-b-2 border-transparent px-2.5 py-2 text-[12.5px] text-muted-foreground hover:text-foreground",
                isActive && "border-brand text-foreground",
              )
            }
          >
            {t.label}
          </NavLink>
        ))}
      </nav>
      <div className="mx-auto w-full max-w-[960px] flex-1 px-6 py-5">
        <Outlet />
      </div>
    </div>
  );
}
