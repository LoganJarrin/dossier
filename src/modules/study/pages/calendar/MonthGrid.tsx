import { cn } from "@/lib/utils";
import type { CalItem, DayItems } from "../../api";
import { formatRange } from "../../lib/dates";

const HEAD = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"] as const;
const VISIBLE = 3;

export function MonthGrid({
  month,
  today,
  selected,
  onSelect,
  days,
}: {
  month: string;
  today: string;
  selected: string;
  onSelect: (day: string) => void;
  days: DayItems[];
}) {
  return (
    <div className="grid grid-cols-7 overflow-hidden rounded-md border">
      {HEAD.map((h) => (
        <div key={h} className="micro-label border-b bg-muted/40 px-2 py-1.5">
          {h}
        </div>
      ))}
      {days.map((d) => {
        const out = d.day.slice(0, 7) !== month;
        return (
          <button
            key={d.day}
            type="button"
            aria-label={d.day}
            onClick={() => onSelect(d.day)}
            className={cn(
              "flex min-h-[92px] flex-col gap-0.5 border-r border-b border-hairline p-1.5 text-left text-[11.5px] transition-colors hover:bg-accent/60 [&:nth-child(7n)]:border-r-0",
              out && "text-faint",
              d.day === selected && "bg-accent",
            )}
          >
            <span className="flex items-center gap-1.5">
              <span
                className={cn(
                  "tabular grid h-5 min-w-5 place-items-center rounded px-1 text-[12px]",
                  d.day === today && "bg-brand text-white",
                )}
              >
                {Number(d.day.slice(8))}
              </span>
              {d.office && <span className="text-[10.5px] text-faint">Office</span>}
              {d.items.length > 0 && <span className="ml-auto tabular text-[10.5px] text-faint">{d.items.length}</span>}
            </span>
            {d.absent && <span className="truncate text-muted-foreground italic">Missed school</span>}
            {d.items.slice(0, VISIBLE).map((item) => (
              <Chip key={item.key} item={item} />
            ))}
            {d.items.length > VISIBLE && <span className="text-faint">+{d.items.length - VISIBLE}</span>}
          </button>
        );
      })}
    </div>
  );
}

function Chip({ item }: { item: CalItem }) {
  return (
    <span
      className={cn(
        "truncate rounded px-1 py-px",
        item.test ? "bg-brand/12 text-brand" : item.source === "google" ? "text-muted-foreground" : "bg-muted",
      )}
    >
      {item.start !== "" && <span className="mr-1 tabular opacity-70">{formatRange(item.start, "")}</span>}
      {item.title}
    </span>
  );
}
