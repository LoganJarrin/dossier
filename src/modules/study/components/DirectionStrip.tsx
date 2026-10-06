import { formatShort } from "../lib/dates";

/**
 * Seven days of direction. A filled cell means the day moved; an empty one looks
 * exactly like a day that has not happened yet. No streak, no count, no red.
 */
export function DirectionStrip({ strip }: { strip: { day: string; fraction: number }[] }) {
  return (
    <div className="flex items-center gap-3">
      <span className="micro-label">Direction</span>
      <div className="flex gap-1">
        {strip.map(({ day, fraction }) => (
          <span
            key={day}
            title={formatShort(day)}
            className="relative h-2.5 w-7 overflow-hidden rounded-sm border border-hairline"
          >
            <span className="absolute inset-y-0 left-0 bg-brand/70" style={{ width: `${Math.round(fraction * 100)}%` }} />
          </span>
        ))}
      </div>
      <span className="text-[11.5px] text-faint">last {strip.length} days</span>
    </div>
  );
}
