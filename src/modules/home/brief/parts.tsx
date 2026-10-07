import type { ReactNode } from "react";
import { Link } from "react-router";
import { cn } from "@/lib/utils";
import type { Section } from "../api";

export type Tone = "running" | "needs" | "done" | "failed" | "muted";

const DOT: Record<Tone, string> = {
  running: "bg-running",
  needs: "bg-needs",
  done: "bg-done",
  failed: "bg-failed",
  muted: "bg-muted-foreground/40",
};

export function Dot({ tone, className }: { tone: Tone; className?: string }) {
  return <span aria-hidden className={cn("inline-block size-1.5 shrink-0 rounded-full", DOT[tone], className)} />;
}

/** One cell of the hairline grid: micro-label header, optional meta and link. */
export function Cell({
  label,
  meta,
  to,
  className,
  children,
}: {
  label: string;
  meta?: ReactNode;
  to?: string;
  className?: string;
  children: ReactNode;
}) {
  return (
    <section className={cn("relative min-w-0 bg-card p-3.5", className)}>
      <header className="mb-2.5 flex items-center gap-2">
        <span className="micro-label">{label}</span>
        {meta !== undefined && <span className="text-[11px] text-muted-foreground tabular">{meta}</span>}
        {to && (
          <Link to={to} className="ml-auto text-[11px] text-muted-foreground hover:text-foreground">
            Open
          </Link>
        )}
      </header>
      {children}
    </section>
  );
}

/** A large, light numeral with a small caption (ZeroLeaks stat). */
export function Stat({ value, label, tone }: { value: ReactNode; label: string; tone?: Tone }) {
  return (
    <div className="min-w-0">
      <div className="text-[22px] font-light leading-none tracking-tight tabular">{value}</div>
      <div className="mt-1 flex items-center gap-1.5 text-[11px] text-muted-foreground">
        {tone && <Dot tone={tone} />}
        {label}
      </div>
    </div>
  );
}

export function Quiet({ children }: { children: ReactNode }) {
  return <p className="text-[12.5px] leading-relaxed text-muted-foreground">{children}</p>;
}

/** A hint line; "Settings" in the text becomes a link to the Settings page. */
export function Hint({ text }: { text: string }) {
  const at = text.indexOf("Settings");
  if (at < 0) return <Quiet>{text}</Quiet>;
  return (
    <Quiet>
      {text.slice(0, at)}
      <Link to="/settings" className="text-foreground underline underline-offset-4">
        Settings
      </Link>
      {text.slice(at + "Settings".length)}
    </Quiet>
  );
}

/** A thin hatched "remaining" bar with a solid done part. */
export function Bar({ done, total }: { done: number; total: number }) {
  const pct = total > 0 ? Math.min(100, Math.round((done / total) * 100)) : 0;
  return (
    <div
      className="h-1 w-full overflow-hidden rounded-full bg-[repeating-linear-gradient(135deg,var(--color-hairline)_0_2px,transparent_2px_4px)]"
      role="progressbar"
      aria-valuenow={done}
      aria-valuemax={total}
    >
      <div className="h-full rounded-full bg-foreground/70" style={{ width: `${pct}%` }} />
    </div>
  );
}

/**
 * Render a section's non-data states. Returns null when the section has data
 * to show, so callers render their body; any hint is shown under it.
 */
export function SectionState<T>({ section }: { section: Section<T> }) {
  if (section.status === "error") {
    return (
      <p className="flex items-center gap-1.5 text-[12.5px] text-muted-foreground">
        <Dot tone="failed" /> {section.hint ?? "Could not load this section."}
      </p>
    );
  }
  if (!section.data) return section.hint ? <Hint text={section.hint} /> : <Quiet>Nothing yet.</Quiet>;
  return null;
}

export function fmtTime(iso: string): string {
  return new Date(iso).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
}

/** "in 5m", "in 1h 20m". */
export function fmtIn(ms: number): string {
  const mins = Math.max(0, Math.round(ms / 60_000));
  if (mins < 60) return `${mins}m`;
  const h = Math.floor(mins / 60);
  const m = mins % 60;
  return m ? `${h}h ${m}m` : `${h}h`;
}
