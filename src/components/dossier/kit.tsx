import type { ReactNode } from "react";
import { Skeleton } from "@/components/ui/skeleton";
import { errorMessage } from "@/lib/ipc";
import { cn } from "@/lib/utils";

export function Empty({ children }: { children: ReactNode }) {
  return <p className="py-3 text-[12.5px] text-muted-foreground">{children}</p>;
}

/** What a page shows before its data arrives: a skeleton, or the error if the load failed. */
export function Pending({ error, className = "mx-auto w-full max-w-[860px] px-6 pt-8" }: { error?: unknown; className?: string }) {
  if (error) {
    return (
      <div className={cn(className, "text-[13px] text-muted-foreground")}>
        Couldn’t load this page: {errorMessage(error)}
      </div>
    );
  }
  return (
    <div className={cn(className, "space-y-3")}>
      <Skeleton className="h-5 w-48" />
      <Skeleton className="h-4 w-full" />
      <Skeleton className="h-4 w-2/3" />
    </div>
  );
}
