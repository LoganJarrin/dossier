/**
 * The plan an ExitPlanMode call proposes, and what "Implement plan" does
 * with it. Pure and import-free, so `node --test` can run it.
 */

export const PLAN_TOOL = "ExitPlanMode";

/** The follow-up sent when the plan is implemented without a prompt to approve. */
export const IMPLEMENT_PROMPT = "Implement the plan.";

/** The plan text from an ExitPlanMode input (`{plan}`), trimmed; null when there is none. */
export function planText(inputJson: string | null | undefined): string | null {
  if (!inputJson) return null;
  try {
    const v: unknown = JSON.parse(inputJson);
    if (!v || typeof v !== "object" || Array.isArray(v)) return null;
    const plan = (v as Record<string, unknown>).plan;
    return typeof plan === "string" && plan.trim() ? plan.trim() : null;
  } catch {
    return null;
  }
}

/** The mode a thread leaves Plan mode for: the default setting, or Auto when the default is Plan itself. */
export function modeAfterPlan<M extends string>(defaultMode: M): M | "auto" {
  return defaultMode === "plan" ? "auto" : defaultMode;
}

interface PendingLike {
  toolName: string;
  runId: number;
  toolUseId?: string | null;
}

/**
 * The pending ExitPlanMode prompt a plan card answers: the one about this
 * call, or (for a prompt stored without its call id) any in the same run.
 */
export function promptForPlan<P extends PendingLike>(pending: readonly P[], runId: number, itemId: string): P | undefined {
  const plans = pending.filter((p) => p.toolName === PLAN_TOOL);
  return plans.find((p) => p.toolUseId === itemId) ?? plans.find((p) => !p.toolUseId && p.runId === runId);
}
