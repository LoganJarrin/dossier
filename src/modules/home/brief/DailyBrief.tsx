import { useState } from "react";
import { Link } from "react-router";
import { useQueryClient } from "@tanstack/react-query";
import { CalendarRange, RefreshCw, Sparkles } from "lucide-react";
import { toast } from "sonner";
import { errorMessage, today } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { homeKeys, regenerateFocus, useBrief, useFocus, type Brief, type SectionId } from "../api";

import { isSunday } from "../week/dates";
import { Quiet } from "./parts";
import { AgentsCell, CalendarCell, MailCell, NewsCell, StudyCell, TrainingCell } from "./sections";
import { useNow } from "@/lib/hooks";

function renderCell(id: SectionId, b: Brief, now: Date, wide: boolean) {
  const className = wide ? "md:col-span-2" : undefined;
  switch (id) {
    case "calendar":
      return b.calendar && <CalendarCell key={id} section={b.calendar} now={now} className={className} />;
    case "study":
      return b.study && <StudyCell key={id} section={b.study} now={now} className={className} />;
    case "training":
      return b.training && <TrainingCell key={id} section={b.training} now={now} className={className} />;
    case "agents":
      return b.agents && <AgentsCell key={id} section={b.agents} now={now} className={className} />;
    case "mail":
      return b.mail && <MailCell key={id} section={b.mail} now={now} className={className} />;
    case "news":
      return b.news && <NewsCell key={id} section={b.news} now={now} className={className} />;
  }
}

/**
 * The calendar spans the full width; the rest pair up. A cell left without a
 * partner (before the calendar or at the end) spans too, so the hairline grid
 * never shows an empty slot.
 */
export function layout(order: SectionId[]): { id: SectionId; wide: boolean }[] {
  const out: { id: SectionId; wide: boolean }[] = [];
  let pending = -1;
  const widenPending = () => {
    if (pending >= 0) out[pending] = { ...out[pending], wide: true };
    pending = -1;
  };
  for (const id of order) {
    if (id === "calendar") {
      widenPending();
      out.push({ id, wide: true });
    } else if (pending >= 0) {
      out.push({ id, wide: false });
      pending = -1;
    } else {
      pending = out.length;
      out.push({ id, wide: false });
    }
  }
  widenPending();
  return out;
}

function FocusLineView({ day, enabled }: { day: string; enabled: boolean }) {
  const qc = useQueryClient();
  const focus = useFocus(day, enabled);
  const [busy, setBusy] = useState(false);
  if (!enabled) return null;
  const regenerate = async () => {
    setBusy(true);
    try {
      qc.setQueryData(homeKeys.focus(day), await regenerateFocus(day));
    } catch (e) {
      toast.error(`The focus line could not be written: ${errorMessage(e)}`);
    } finally {
      setBusy(false);
    }
  };
  const text = focus.data?.text;
  return (
    <div className="mt-2 flex items-center gap-2 text-[12.5px]">
      <Sparkles className="size-3.5 shrink-0 text-muted-foreground" />
      {focus.isLoading || busy ? (
        <span className="h-3 w-64 animate-pulse rounded bg-muted" />
      ) : text ? (
        <span className="text-foreground/90">{text}</span>
      ) : (
        <span className="text-muted-foreground">
          {focus.isError ? "The focus line could not be written right now." : "No focus line yet."}
        </span>
      )}
      <button
        type="button"
        onClick={regenerate}
        disabled={busy}
        className="ml-auto text-[11px] text-muted-foreground hover:text-foreground disabled:opacity-50"
      >
        Rewrite
      </button>
    </div>
  );
}

/** Home → the Daily Brief, the first Home widget. */
export function DailyBrief() {
  const now = useNow(30_000);
  const day = today(now);
  const brief = useBrief(day);
  const qc = useQueryClient();
  const b = brief.data;

  return (
    <section aria-label="Daily brief" className="relative rounded-lg border bg-card/60">
      <header className="px-3.5 pt-3 pb-3">
        <div className="flex items-center gap-2">
          <span className="micro-label">Daily brief</span>
          <span className="text-[11px] text-muted-foreground tabular">
            {now.toLocaleDateString(undefined, { weekday: "short", month: "short", day: "numeric" })}
          </span>
          {isSunday(now) && (
            <Link
              to="/week"
              className="ml-auto flex items-center gap-1 rounded-full border px-2 py-0.5 text-[11px] text-muted-foreground hover:text-foreground"
            >
              <CalendarRange className="size-3" />
              Weekly review
            </Link>
          )}
          <button
            type="button"
            title="Refresh"
            aria-label="Refresh the brief"
            onClick={() => qc.invalidateQueries({ queryKey: ["home", "brief"] })}
            className={cn("text-muted-foreground hover:text-foreground", !isSunday(now) && "ml-auto")}
          >
            <RefreshCw className={cn("size-3.5", brief.isFetching && "animate-spin")} />
          </button>
        </div>
        {b ? (
          // The greeting now heads Home's snapshot; the brief keeps its summary.
          <p className="mt-1.5 text-[14px] text-muted-foreground">{b.summary}</p>
        ) : brief.isError ? (
          <div className="mt-1.5">
            <Quiet>The brief could not be assembled: {errorMessage(brief.error)}</Quiet>
          </div>
        ) : (
          <div className="mt-2 h-4 w-80 animate-pulse rounded bg-muted" />
        )}
        {b && <FocusLineView day={day} enabled={b.focusEnabled} />}
      </header>
      {b && b.order.length > 0 && (
        <div className="grid grid-cols-1 gap-px overflow-hidden rounded-b-lg border-t bg-hairline md:grid-cols-2">
          {layout(b.order as SectionId[]).map(({ id, wide }) => renderCell(id, b, now, wide))}
        </div>
      )}
    </section>
  );
}
