import type { ReactNode } from "react";
import { ChevronRight, X } from "lucide-react";
import { Checkbox } from "@/components/ui/checkbox";
import { Skeleton } from "@/components/ui/skeleton";
import { PageHeader } from "@/components/dossier/PageHeader";
import { cn } from "@/lib/utils";

/**
 * Study's page grammar. Calm and judgement-free: hairlines, micro-labels, tabular
 * numbers, and one accent (`text-brand`) reserved for numbers worth reading.
 * Nothing here renders red.
 */

export function StudyPage({
  title,
  description,
  actions,
  children,
}: {
  title: string;
  description?: string;
  actions?: ReactNode;
  children: ReactNode;
}) {
  return (
    <div className="flex min-h-full flex-col">
      <PageHeader title={title} description={description} actions={actions} />
      <div className="mx-auto w-full max-w-[860px] px-6 pt-5 pb-16">{children}</div>
    </div>
  );
}

export function H2({ children, aside }: { children: ReactNode; aside?: ReactNode }) {
  return (
    <div className="mt-9 mb-3 flex items-baseline gap-3 border-b pb-2 first:mt-2">
      <h2 className="text-[13.5px] font-medium">{children}</h2>
      {aside !== undefined && <div className="ml-auto text-[12px] text-muted-foreground">{aside}</div>}
    </div>
  );
}

export function H3({ children, aside }: { children: ReactNode; aside?: ReactNode }) {
  return (
    <div className="mt-6 mb-2 flex items-baseline gap-3">
      <h3 className="micro-label">{children}</h3>
      {aside !== undefined && <div className="ml-auto text-[11.5px] text-muted-foreground">{aside}</div>}
    </div>
  );
}

/** Notion-style property rows under the page title. */
export function Props({ rows }: { rows: { label: string; value: ReactNode }[] }) {
  return (
    <dl className="grid grid-cols-[132px_1fr] gap-x-4 gap-y-2 text-[13px]">
      {rows.map((row) => (
        <div key={row.label} className="contents">
          <dt className="micro-label pt-0.5">{row.label}</dt>
          <dd className="flex flex-wrap items-center gap-1.5">{row.value}</dd>
        </div>
      ))}
    </dl>
  );
}

export function Row({ children, className, style }: { children: ReactNode; className?: string; style?: React.CSSProperties }) {
  return (
    <div className={cn("flex items-center gap-3 border-b border-hairline py-2 text-[13px] last:border-b-0", className)} style={style}>
      {children}
    </div>
  );
}

export function Tag({ children, tone = "muted" }: { children: ReactNode; tone?: "accent" | "muted" | "outline" }) {
  return (
    <span
      className={cn(
        "inline-flex h-5 items-center rounded px-1.5 text-[11.5px] whitespace-nowrap",
        tone === "accent" && "bg-brand/12 text-brand",
        tone === "muted" && "bg-muted text-muted-foreground",
        tone === "outline" && "border text-muted-foreground",
      )}
    >
      {children}
    </span>
  );
}

/** A plain fill bar; the remainder is hatched, never a warning colour. */
export function Meter({ fraction, className }: { fraction: number; className?: string }) {
  const pct = Math.round(Math.min(1, Math.max(0, fraction)) * 100);
  return (
    <div
      className={cn("h-1.5 w-full overflow-hidden rounded-full border border-hairline", className)}
      style={{ backgroundImage: "repeating-linear-gradient(135deg, var(--hairline) 0 2px, transparent 2px 5px)" }}
      role="meter"
      aria-valuenow={pct}
      aria-valuemin={0}
      aria-valuemax={100}
    >
      <div className="h-full rounded-full bg-brand" style={{ width: `${pct}%` }} />
    </div>
  );
}

export function DeleteButton({ title, onClick }: { title: string; onClick: () => void }) {
  return (
    <button
      type="button"
      title={title}
      aria-label={title}
      onClick={onClick}
      className="grid size-6 place-items-center rounded text-faint hover:bg-muted hover:text-foreground"
    >
      <X className="size-3.5" />
    </button>
  );
}

export function Toggle({ summary, children, defaultOpen }: { summary: string; children: ReactNode; defaultOpen?: boolean }) {
  return (
    <details className="group mt-6 rounded-md border border-hairline" open={defaultOpen}>
      <summary className="flex cursor-pointer list-none items-center gap-2 px-3 py-2 text-[12.5px] text-muted-foreground select-none hover:text-foreground">
        <ChevronRight className="size-3.5 transition-transform group-open:rotate-90" />
        {summary}
      </summary>
      <div className="border-t border-hairline px-3 py-3 text-[13px] leading-relaxed">{children}</div>
    </details>
  );
}

export function Callout({ children }: { children: ReactNode }) {
  return (
    <div className="my-3 rounded-md border border-hairline bg-muted/50 px-3.5 py-2.5 text-[13px] leading-relaxed">
      {children}
    </div>
  );
}

export function Hint({ children }: { children: ReactNode }) {
  return <p className="mt-2 text-[12px] leading-relaxed text-muted-foreground">{children}</p>;
}

export function Num({ children, accent, className }: { children: ReactNode; accent?: boolean; className?: string }) {
  return <span className={cn("tabular font-mono text-[12.5px]", accent && "text-brand", className)}>{children}</span>;
}

export function CheckRow({
  checked,
  onChange,
  label,
  detail,
  hotkey,
}: {
  checked: boolean;
  onChange: (next: boolean) => void;
  label: ReactNode;
  detail?: ReactNode;
  hotkey?: string;
}) {
  return (
    <label className="flex cursor-pointer items-start gap-3 border-b border-hairline py-2.5 text-[13px] last:border-b-0">
      <Checkbox className="mt-0.5" checked={checked} onCheckedChange={(v) => onChange(v === true)} />
      <span className="min-w-0 flex-1">
        <span className={cn(checked && "text-muted-foreground")}>{label}</span>
        {detail && <span className="block text-[12px] text-muted-foreground">{detail}</span>}
      </span>
      {hotkey && <kbd className="rounded border px-1.5 font-mono text-[10.5px] text-faint">{hotkey}</kbd>}
    </label>
  );
}

export function Loading() {
  return (
    <div className="mx-auto w-full max-w-[860px] space-y-3 px-6 pt-8">
      <Skeleton className="h-5 w-48" />
      <Skeleton className="h-4 w-full" />
      <Skeleton className="h-4 w-2/3" />
    </div>
  );
}

/** A table with hairline rows, for logs. */
export function Table({ head, children }: { head?: string[]; children: ReactNode }) {
  return (
    <div className="mt-2 overflow-x-auto">
      <table className="w-full border-collapse text-[13px]">
        {head && (
          <thead>
            <tr>
              {head.map((h, i) => (
                <th key={i} className="micro-label border-b py-1.5 pr-3 text-left font-medium">
                  {h}
                </th>
              ))}
            </tr>
          </thead>
        )}
        <tbody className="[&_td]:border-b [&_td]:border-hairline [&_td]:py-1.5 [&_td]:pr-3 [&_td]:align-top">{children}</tbody>
      </table>
    </div>
  );
}

export const selectClass =
  "h-8 rounded-lg border border-input bg-transparent px-2 text-[13px] outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 dark:bg-input/30";

export function FormRow({ children, onSubmit }: { children: ReactNode; onSubmit: (e: React.FormEvent) => void }) {
  return (
    <form onSubmit={onSubmit} className="my-3 flex flex-wrap items-center gap-2">
      {children}
    </form>
  );
}
