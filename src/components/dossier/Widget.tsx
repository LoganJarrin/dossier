import type { ReactNode } from "react";
import type { LucideIcon } from "lucide-react";
import { cn } from "@/lib/utils";

interface WidgetProps {
  title: string;
  icon?: LucideIcon;
  count?: number | string;
  action?: ReactNode;
  className?: string;
  children: ReactNode;
}

/** Quiet Berth-style card used on Home and in module overviews. */
export function Widget({ title, icon: Icon, count, action, className, children }: WidgetProps) {
  return (
    <section className={cn("rounded-lg border bg-card/60 p-3.5", className)}>
      <header className="mb-2.5 flex items-center gap-2 text-[12.5px] text-foreground/90">
        {Icon && <Icon className="size-3.5 text-muted-foreground" />}
        <span className="font-medium">{title}</span>
        {count !== undefined && <span className="text-muted-foreground tabular">{count}</span>}
        <span className="ml-auto">{action}</span>
      </header>
      {children}
    </section>
  );
}

export { Empty } from "./kit";
