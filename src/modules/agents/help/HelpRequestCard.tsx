import { useState } from "react";
import { Link } from "react-router";
import { Check, LifeBuoy, Loader2, X } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Textarea } from "@/components/ui/textarea";
import { cn } from "@/lib/utils";
import { formatWhen } from "../watcher";
import { useHelpDecision, type HelpRequest } from "./api";
import { actionLabel, cardMode, paramSummary, statusLabel, statusTone, type Tone } from "./format";

const TONE: Record<Tone, string> = {
  needs: "border-needs/40 bg-needs/5",
  running: "border-running/40 bg-running/5",
  done: "border-done/30",
  failed: "border-failed/40 bg-failed/5",
  muted: "",
};

const TEXT: Record<Tone, string> = {
  needs: "text-needs",
  running: "text-running",
  done: "text-done",
  failed: "text-failed",
  muted: "text-muted-foreground",
};

function Actions({ r }: { r: HelpRequest }) {
  const { approve, decline, answer, busy } = useHelpDecision(r.threadId);
  const [text, setText] = useState("");
  const mode = cardMode(r);
  if (mode === "none") return null;
  const note = text.trim() || undefined;
  const placeholder =
    mode === "answer" ? "Your answer for the agent…" : mode === "manual" ? "Optional note for the agent (what you did)…" : "Optional note for the agent when declining…";
  return (
    <div className="mt-2 space-y-2">
      <Textarea value={text} onChange={(e) => setText(e.target.value)} placeholder={placeholder} className="min-h-[44px] text-[12.5px]" />
      <div className="flex flex-wrap gap-2">
        {mode === "approve" && (
          <Button size="sm" onClick={() => approve.mutate(r.id)} disabled={busy} title="Dossier runs this with your credentials, then resumes the thread">
            <Check />Approve
          </Button>
        )}
        {mode === "answer" && (
          <Button size="sm" onClick={() => answer.mutate({ id: r.id, text: note })} disabled={busy || !note}>
            <Check />Answer
          </Button>
        )}
        {mode === "manual" && (
          <Button size="sm" onClick={() => answer.mutate({ id: r.id, text: note })} disabled={busy}>
            <Check />Done
          </Button>
        )}
        <Button size="sm" variant="outline" onClick={() => decline.mutate({ id: r.id, note })} disabled={busy}>
          <X />Decline
        </Button>
      </div>
    </div>
  );
}

/** One help request: what the agent asked, its state, and the owner's controls. */
export function HelpRequestCard({ request: r, showThread = false }: { request: HelpRequest; showThread?: boolean }) {
  const tone = statusTone(r.status);
  const param = paramSummary(r);
  return (
    <div className={cn("rounded-lg border p-3 text-[12.5px]", TONE[tone])}>
      <div className="mb-1 flex flex-wrap items-center gap-x-2 gap-y-1">
        <LifeBuoy className={cn("size-3.5", TEXT[tone])} />
        <span className={cn("micro-label", TEXT[tone])}>Help request #{r.id} · {actionLabel(r.action)}</span>
        <span className={cn("inline-flex items-center gap-1 text-[11.5px]", TEXT[tone])}>
          {r.status === "running" && <Loader2 className="size-3 animate-spin" />}
          {statusLabel(r.status)}
          {r.autoApproved && r.status !== "pending" && " · approved automatically"}
        </span>
        <span className="ml-auto text-[11px] text-faint">{formatWhen(r.createdAt)}</span>
      </div>
      {showThread && (
        <Link to={`/agents/${r.threadId}`} className="mb-1 block text-[11.5px] text-muted-foreground hover:text-foreground">
          {r.repoName} · {r.threadTitle}
        </Link>
      )}
      <p className="selectable whitespace-pre-wrap">{r.reason}</p>
      {param && <p className="selectable mt-1 font-mono text-[11.5px] text-muted-foreground">{param}</p>}
      {r.details && (
        <details className="mt-1">
          <summary className="cursor-pointer text-[11.5px] text-muted-foreground">Details from the agent</summary>
          <pre className="selectable mt-1 max-h-48 overflow-auto rounded bg-muted/60 p-2 font-mono text-[11.5px] whitespace-pre-wrap">{r.details}</pre>
        </details>
      )}
      {r.note && <p className="mt-1 text-[11.5px] text-muted-foreground">Your note: {r.note}</p>}
      {r.result && (
        <pre className="selectable mt-2 max-h-48 overflow-auto rounded bg-muted/60 p-2 font-mono text-[11.5px] whitespace-pre-wrap">{r.result}</pre>
      )}
      {r.deliveredAt && r.status !== "pending" && <p className="mt-1 text-[11px] text-faint">Sent back to the thread {formatWhen(r.deliveredAt)}</p>}
      <Actions r={r} />
    </div>
  );
}
