import type { ButtonHTMLAttributes, ReactNode } from "react";
import { cn } from "@/lib/utils";

/** Uppercase hairline section label, ZeroLeaks style. */
export function Section({ title, aside, children, className }: {
  title: string;
  aside?: ReactNode;
  children: ReactNode;
  className?: string;
}) {
  return (
    <section className={cn("mb-6", className)}>
      <div className="mb-2 flex items-center gap-3">
        <h2 className="micro-label">{title}</h2>
        <span className="h-px flex-1 bg-hairline" />
        {aside && <span className="font-mono text-[11px] text-muted-foreground tabular">{aside}</span>}
      </div>
      {children}
    </section>
  );
}

/** "key ……… value" row. */
export function StatRow({ k, v, sub, accent }: { k: string; v: ReactNode; sub?: ReactNode; accent?: boolean }) {
  return (
    <div className="flex items-baseline justify-between border-b border-hairline py-1.5 text-[13px] last:border-b-0">
      <span className="text-muted-foreground">{k}</span>
      <span className={cn("font-mono tabular", accent && "text-done")}>
        {v}
        {sub && <span className="ml-1 text-[11px] text-muted-foreground">{sub}</span>}
      </span>
    </div>
  );
}

/** Thin progress bar; the remainder is hatched like the light references. */
export function Meter({ value, className }: { value: number; className?: string }) {
  const w = Math.max(0, Math.min(100, value));
  return (
    <div
      className={cn("h-1.5 w-full overflow-hidden rounded-full bg-muted", className)}
      style={{
        backgroundImage:
          "repeating-linear-gradient(135deg, transparent 0 3px, color-mix(in oklch, var(--foreground) 8%, transparent) 3px 4px)",
      }}
    >
      <div className="h-full rounded-full bg-brand transition-[width]" style={{ width: `${w}%` }} />
    </div>
  );
}

/** Small toggle chip used for skip / alt / variant pills. */
export function Chip({ on, className, ...props }: ButtonHTMLAttributes<HTMLButtonElement> & { on?: boolean }) {
  return (
    <button
      type="button"
      {...props}
      className={cn(
        "inline-flex h-6 items-center gap-1 rounded-md border px-2 text-[11.5px] text-muted-foreground transition-colors hover:bg-muted hover:text-foreground disabled:opacity-40",
        on && "border-brand/50 bg-brand/10 text-foreground",
        className,
      )}
    />
  );
}

/** Status dot coloured by verdict / reco kind. */
export function Dot({ tone }: { tone: "done" | "needs" | "failed" | "running" | "muted" }) {
  const map = {
    done: "bg-done",
    needs: "bg-needs",
    failed: "bg-failed",
    running: "bg-running",
    muted: "bg-faint",
  } as const;
  return <span className={cn("inline-block size-1.5 shrink-0 rounded-full", map[tone])} />;
}

export function Hint({ children, className }: { children: ReactNode; className?: string }) {
  return <p className={cn("text-[12.5px] leading-relaxed text-muted-foreground", className)}>{children}</p>;
}
