import { useMemo } from "react";
import { useMutation, useQuery } from "@tanstack/react-query";
import { toast } from "sonner";
import { errorMessage } from "@/lib/ipc";
import type { Model } from "../api";
import { moduleAction } from "@/lib/query";
import { commands } from "@/lib/bindings";
import type { AutomationKind, RuleThread } from "@/lib/bindings";
export type { AutomationKind, RuleThread };
import type { SentMark_Serialize, TestPreview_Serialize } from "@/lib/bindings";
import type { RuleView_Serialize } from "@/lib/bindings";
export type SentMark = SentMark_Serialize;
export type TestPreview = TestPreview_Serialize;

// Types mirror src-tauri/src/modules/agents/mail_auto/model.rs (camelCase).

export type MailRule = RuleView_Serialize;

export interface MailRuleInput {
  id?: number | null;
  enabled: boolean;
  name: string;
  account: string | null;
  senders: string[];
  subjectRegex: string | null;
  kind: AutomationKind;
  repoId: number | null;
  projectRepos: Record<string, number>;
  threadTitle: string;
  model: Model;
}

/** `account|messageId` → mark. */
export type SentMarks = Map<string, SentMark>;

export const KIND_LABELS: Record<AutomationKind, string> = { sentry: "Sentry", vercel: "Vercel", generic: "Any email" };

export const mailAutoKeys = {
  all: ["agents", "mailAuto"] as const,
  rules: ["agents", "mailAuto", "rules"] as const,
  sent: ["agents", "mailAuto", "sent"] as const,
};

export const mailAutoApi = {
  rules: () => commands.agentsMailRulesList(),
  save: (input: MailRuleInput) => commands.agentsMailRuleSave(input),
  setEnabled: (id: number, enabled: boolean) => commands.agentsMailRuleSetEnabled(id, enabled),
  remove: (id: number) => commands.agentsMailRuleDelete(id),
  test: (id: number) => commands.agentsMailRuleTest(id),
  sent: () => commands.agentsMailSent(),
};

export const useMailRules = () => useQuery({ queryKey: mailAutoKeys.rules, queryFn: mailAutoApi.rules });

/** Mail rows that went to an automation thread, for the Mail page's chips. */
export function useMailSentMarks(): SentMarks {
  const q = useQuery({ queryKey: mailAutoKeys.sent, queryFn: mailAutoApi.sent, refetchInterval: 60_000 });
  return useMemo(() => new Map((q.data ?? []).map((m) => [`${m.account}|${m.messageId}`, m])), [q.data]);
}

const useRuleAction = moduleAction(mailAutoKeys.all);

export const useSaveRule = () => useRuleAction((input: MailRuleInput) => mailAutoApi.save(input), "Automation saved.");
export const useSetRuleEnabled = () =>
  useRuleAction((p: { id: number; enabled: boolean }) => mailAutoApi.setEnabled(p.id, p.enabled));
export const useDeleteRule = () => useRuleAction((id: number) => mailAutoApi.remove(id), "Automation removed.");
export const useTestRule = () =>
  useMutation({ mutationFn: (id: number) => mailAutoApi.test(id), onError: (e) => toast.error(errorMessage(e)) });

/** A rule as the editable input it came from. */
export function toInput(r: MailRule): MailRuleInput {
  return {
    id: r.id,
    enabled: r.enabled,
    name: r.name,
    account: r.account,
    senders: r.senders,
    subjectRegex: r.subjectRegex,
    kind: r.kind,
    repoId: r.repoId,
    projectRepos: r.projectRepos,
    threadTitle: r.threadTitle,
    model: r.model,
  };
}
