import { Suspense, type ReactNode } from "react";
import { Pending } from "@/components/dossier/kit";

/** Wraps a lazily loaded page or block: the skeleton shows while its code loads. */
export function Lazy({ children, className }: { children: ReactNode; className?: string }) {
  return <Suspense fallback={<Pending className={className} />}>{children}</Suspense>;
}
