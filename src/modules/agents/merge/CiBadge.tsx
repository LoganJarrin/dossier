import { Check, GitMerge, Loader2, X } from "lucide-react";
import { cn } from "@/lib/utils";
import type { CiState, MergeInfo } from "./api";

const CI: Record<CiState, { label: string; className: string }> = {
  pass: { label: "Checks pass", className: "text-done" },
  fail: { label: "Checks failing", className: "text-failed" },
  pending: { label: "Checks running", className: "text-running" },
  none: { label: "No checks", className: "text-muted-foreground" },
};

function CiIcon({ state }: { state: CiState }) {
  const c = "size-3 shrink-0";
  if (state === "pass") return <Check className={c} />;
  if (state === "fail") return <X className={c} />;
  if (state === "pending") return <Loader2 className={cn(c, "animate-spin")} />;
  return <span className="inline-block size-1.5 shrink-0 rounded-full bg-faint" />;
}

/** Pass / fail / pending chip for a thread's PR or pushed branch. */
export function CiBadge({ merge, compact = false }: { merge: MergeInfo | null | undefined; compact?: boolean }) {
  if (!merge) return null;
  const hasPr = merge.prNumber !== null;
  if (merge.prState === "merged") {
    return (
      <span className="inline-flex items-center gap-1 rounded-full border px-1.5 py-0.5 font-mono text-[10.5px] text-done tabular">
        <GitMerge className="size-3" />
        {hasPr ? `#${merge.prNumber} merged` : "merged"}
      </span>
    );
  }
  if (!hasPr && merge.ciState === "none") return null;
  const ci = CI[merge.ciState];
  const failingNames = merge.checks.filter((c) => c.bucket === "fail" || c.bucket === "cancel").map((c) => c.name);
  return (
    <span
      title={failingNames.length > 0 ? `Failing: ${failingNames.join(", ")}` : ci.label}
      className={cn("inline-flex items-center gap-1 rounded-full border px-1.5 py-0.5 font-mono text-[10.5px] tabular", ci.className)}
    >
      <CiIcon state={merge.ciState} />
      {hasPr && <span>#{merge.prNumber}</span>}
      {!compact && <span className="font-sans">{ci.label}</span>}
    </span>
  );
}
