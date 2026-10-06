import { useContext, useState } from "react";
import { Check, CheckCheck, Hammer, X } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Textarea } from "@/components/ui/textarea";
import { cn } from "@/lib/utils";
import type { PermissionRequest } from "../api";
import { useAllowForSession, useAnswerPermission } from "../hooks";
import { PLAN_TOOL, planText } from "../transcript/plan";
import { PlanActionsContext, PlanBody } from "../transcript/PlanCard";

interface Question {
  question: string;
  header?: string;
  options: { label: string; description?: string }[];
  multiSelect?: boolean;
}

function parseInput(json: string): Record<string, unknown> {
  try {
    return JSON.parse(json) as Record<string, unknown>;
  } catch {
    return {};
  }
}

function describe(tool: string, input: Record<string, unknown>): string {
  if (tool === "Bash") return String(input.command ?? "");
  if (input.file_path) return String(input.file_path);
  if (input.url) return String(input.url);
  return JSON.stringify(input).slice(0, 400);
}

/** "Bash(npm test:*)" for each stored session rule; empty when none is offered. */
function sessionRules(json: string | null): string[] {
  if (!json) return [];
  try {
    const updates = JSON.parse(json) as { rules?: { toolName?: string; ruleContent?: string }[] }[];
    return updates.flatMap((u) => u.rules ?? []).map((r) => (r.ruleContent ? `${r.toolName}(${r.ruleContent})` : String(r.toolName)));
  } catch {
    return [];
  }
}

/** " · Helper: Fix the flaky test" when a subagent raised the prompt. */
function helperLabel(request: PermissionRequest): string {
  const name = (request as { subagent?: string | null }).subagent;
  return name ? ` · Helper: ${name}` : "";
}

/** Permission or AskUserQuestion card with Allow / Deny (or option cards); ExitPlanMode as the plan with Implement / Keep planning. */
export function PermissionCard({ request, threadId }: { request: PermissionRequest; threadId: string }) {
  const answer = useAnswerPermission(threadId);
  const allowSession = useAllowForSession(threadId);
  // Set on the first click and kept until the card disappears, so one request
  // is answered once (Answer then Skip, or a second click before the list refreshes).
  const [answered, setAnswered] = useState(false);
  const reply = (a: Parameters<typeof answer.mutate>[0]) => {
    if (answered) return;
    setAnswered(true);
    answer.mutate(a, { onError: () => setAnswered(false) });
  };
  const replyForSession = () => {
    if (answered) return;
    setAnswered(true);
    allowSession.mutate(request.requestId, { onError: () => setAnswered(false) });
  };
  const busy = answered || answer.isPending || allowSession.isPending;
  const rules = sessionRules(request.suggestionsJson);
  const input = parseInput(request.inputJson);
  const [message, setMessage] = useState("");
  const [picked, setPicked] = useState<Record<string, string[]>>({});
  const plan = useContext(PlanActionsContext);

  if (request.toolName === PLAN_TOOL) {
    const implement = () => {
      if (!plan) return reply({ requestId: request.requestId, allow: true });
      if (answered) return;
      plan.implement(request);
    };
    return (
      <div className="rounded-lg border border-needs/40 bg-needs/5 p-3">
        <p className="micro-label mb-1.5 text-needs">Plan ready{helperLabel(request)}</p>
        <div className="mb-2 max-h-96 overflow-auto rounded bg-card/60 p-2.5">
          <PlanBody plan={planText(request.inputJson)} />
        </div>
        <Textarea
          value={message}
          onChange={(e) => setMessage(e.target.value)}
          placeholder="What to change, if you keep planning…"
          className="mb-2 min-h-[44px] text-[12.5px]"
        />
        <div className="flex gap-2">
          <Button size="sm" onClick={implement} disabled={busy || !!plan?.busy}><Hammer />Implement plan</Button>
          <Button size="sm" variant="outline" disabled={busy || !!plan?.busy} onClick={() => reply({ requestId: request.requestId, allow: false, message: message || "The owner wants to keep planning." })}>
            <X />Keep planning
          </Button>
        </div>
      </div>
    );
  }

  if (request.toolName === "AskUserQuestion") {
    const questions = (input.questions as Question[] | undefined) ?? [];
    const done = questions.every((q) => (picked[q.question]?.length ?? 0) > 0);
    const toggle = (q: Question, label: string) =>
      setPicked((p) => {
        const cur = p[q.question] ?? [];
        const next = q.multiSelect ? (cur.includes(label) ? cur.filter((l) => l !== label) : [...cur, label]) : [label];
        return { ...p, [q.question]: next };
      });
    const submit = () =>
      reply({
        requestId: request.requestId,
        allow: true,
        updatedInput: {
          questions,
          answers: Object.fromEntries(questions.map((q) => [q.question, (picked[q.question] ?? []).join(", ")])),
        },
      });
    return (
      <div className="rounded-lg border border-needs/40 bg-needs/5 p-3">
        <p className="micro-label mb-2 text-needs">Claude has a question{helperLabel(request)}</p>
        {questions.map((q) => (
          <div key={q.question} className="mb-3">
            {q.header && <p className="text-[11.5px] text-muted-foreground">{q.header}</p>}
            <p className="mb-1.5 text-[13px]">{q.question}</p>
            <div className="grid gap-1.5 sm:grid-cols-2">
              {q.options.map((o) => {
                const on = (picked[q.question] ?? []).includes(o.label);
                return (
                  <button
                    key={o.label}
                    onClick={() => toggle(q, o.label)}
                    className={cn("rounded-md border bg-card px-2.5 py-2 text-left text-[12.5px] hover:bg-accent", on && "border-ring ring-2 ring-ring/30")}
                  >
                    <span className="font-medium">{o.label}</span>
                    {o.description && <span className="block text-[11.5px] text-muted-foreground">{o.description}</span>}
                  </button>
                );
              })}
            </div>
          </div>
        ))}
        <div className="flex gap-2">
          <Button size="sm" onClick={submit} disabled={!done || busy}><Check />Answer</Button>
          <Button size="sm" variant="ghost" disabled={busy} onClick={() => reply({ requestId: request.requestId, allow: false, message: "The owner skipped this question." })}>Skip</Button>
        </div>
      </div>
    );
  }

  return (
    <div className="rounded-lg border border-needs/40 bg-needs/5 p-3">
      <p className="micro-label mb-1 text-needs">Permission · {request.toolName}{helperLabel(request)}</p>
      <pre className="selectable mb-2 max-h-40 overflow-auto rounded bg-muted/60 p-2 font-mono text-[11.5px] whitespace-pre-wrap">{describe(request.toolName, input)}</pre>
      <Textarea
        value={message}
        onChange={(e) => setMessage(e.target.value)}
        placeholder="Optional note for Claude when denying…"
        className="mb-2 min-h-[44px] text-[12.5px]"
      />
      <div className="flex gap-2">
        <Button size="sm" onClick={() => reply({ requestId: request.requestId, allow: true })} disabled={busy}><Check />Allow</Button>
        {rules.length > 0 && (
          <Button
            size="sm"
            variant="outline"
            onClick={replyForSession}
            disabled={busy}
            title={`Claude won't ask again for ${rules.join(", ")} until this run ends.`}
          >
            <CheckCheck />Allow for this session
          </Button>
        )}
        <Button size="sm" variant="outline" onClick={() => reply({ requestId: request.requestId, allow: false, message: message || undefined })} disabled={busy}><X />Deny</Button>
      </div>
      {rules.length > 0 && (
        <p className="mt-1.5 text-[11.5px] text-muted-foreground">Allow for this session covers {rules.join(", ")} until this run ends.</p>
      )}
    </div>
  );
}
