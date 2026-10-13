import type { ReactNode } from "react";
import type { LucideIcon } from "lucide-react";
import { cn } from "@/lib/utils";

/** Section heading from the reference: small icon, 14px title, ghost actions on the right. */
export function SectionTitle({
  icon: Icon,
  title,
  actions,
  className,
}: {
  icon: LucideIcon;
  title: string;
  actions?: ReactNode;
  className?: string;
}) {
  return (
    <div className={cn("mb-3 flex min-h-7 items-center gap-2", className)}>
      <Icon className="size-4 shrink-0 text-muted-foreground" />
      <h2 className="truncate text-[14px] font-medium">{title}</h2>
      {actions && <div className="ml-auto flex shrink-0 items-center gap-1.5">{actions}</div>}
    </div>
  );
}

/** "View all"-style ghost pill. */
export function GhostAction({ children, onClick }: { children: ReactNode; onClick: () => void }) {
  return (
    <button
      type="button"
      onClick={onClick}
      className="h-7 rounded-md border bg-card/60 px-2.5 text-[12px] text-muted-foreground transition-colors hover:bg-muted hover:text-foreground"
    >
      {children}
    </button>
  );
}

export type Tone = "done" | "running" | "needs" | "failed" | "neutral";

const TONE_DOT: Record<Tone, string> = {
  done: "bg-done",
  running: "bg-running",
  needs: "bg-needs",
  failed: "bg-failed",
  neutral: "bg-faint",
};

/** Status chip with a coloured dot, matching the agents StateChip. */
export function ToneChip({ tone, children }: { tone: Tone; children: ReactNode }) {
  return (
    <span className="inline-flex max-w-full items-center gap-1.5 rounded-full border px-2 py-0.5 text-[11px] whitespace-nowrap text-muted-foreground">
      <span className={cn("inline-block size-2 shrink-0 rounded-full", TONE_DOT[tone])} />
      {children}
    </span>
  );
}

/** Diagonal stripes in one colour, for the hatched progress bar. */
export function stripes(color: string, faded = false): string {
  const a = faded ? `color-mix(in oklch, ${color} 22%, transparent)` : color;
  const b = faded ? `color-mix(in oklch, ${color} 8%, transparent)` : `color-mix(in oklch, ${color} 72%, black)`;
  return `repeating-linear-gradient(135deg, ${a} 0 3px, ${b} 3px 6px)`;
}
