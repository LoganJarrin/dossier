import { useRef } from "react";
import { DitherHero } from "@/modules/home/hero/DitherHero";
import { COMPOSER, WIDGETS } from "@/app/registry";
import { today } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { useBrief } from "@/modules/home/api";

import { useAssignmentsWeek } from "@/modules/home/snapshot/assignments";
import { QuickActions } from "@/modules/home/snapshot/QuickActions";
import { RecentActivity } from "@/modules/home/snapshot/RecentActivity";
import { Snapshot } from "@/modules/home/snapshot/Snapshot";
import { useNow } from "@/lib/hooks";

export function HomePage() {
  const now = useNow(60_000);
  const day = today(now);
  const brief = useBrief(day);
  const assignments = useAssignmentsWeek(day);
  const composer = useRef<HTMLTextAreaElement>(null);
  const focusComposer = () => {
    composer.current?.scrollIntoView({ behavior: "smooth", block: "center" });
    composer.current?.focus({ preventScroll: true });
  };
  const date = now.toLocaleDateString(undefined, { weekday: "long", month: "long", day: "numeric" });
  return (
    <div className="pb-16">
      <DitherHero className="h-[360px]">
        <div className="flex h-full flex-col items-center justify-end px-6 pb-6 text-center">
          <p className="mb-1 text-[12px] text-white/70 drop-shadow">{date}</p>
          <h1 className="text-[22px] font-medium tracking-tight text-white drop-shadow-[0_1px_8px_rgba(0,0,0,.5)]">
            What should your agents work on?
          </h1>
        </div>
      </DitherHero>
      <div className="mx-auto -mt-2 w-full max-w-[880px] px-4 sm:px-6">
        <div>
          {COMPOSER ? (
            <COMPOSER inputRef={composer} />
          ) : (
            <div className="rounded-xl border bg-card p-4 text-[13px] text-muted-foreground">
              The composer arrives with the agents module.
            </div>
          )}
        </div>
        <div className="mt-12 space-y-12">
          <Snapshot brief={brief.data} assignments={assignments} day={day} />
          <QuickActions onNewTask={focusComposer} />
          <div className="grid grid-cols-1 gap-3 md:grid-cols-2">
            {WIDGETS.map(({ id, span, Component }) => (
              <div key={id} className={cn("min-w-0 empty:hidden", span === 2 && "md:col-span-2")}>
                <Component />
              </div>
            ))}
          </div>
          <RecentActivity assignments={assignments.items} now={now} />
        </div>
      </div>
    </div>
  );
}
