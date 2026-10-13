import { Plus } from "lucide-react";
import { Button } from "@/components/ui/button";
import { useAccounts } from "@/modules/integrations/api";
import { useRepos } from "../hooks";
import { toInput, useMailRules, useSaveRule } from "./api";
import { RuleCard } from "./RuleCard";

/** Settings → Mail automations. */
export function MailAutomationSettings() {
  const rules = useMailRules();
  const repos = useRepos().data ?? [];
  const accounts = (useAccounts().data ?? []).filter((a) => a.mailEnabled).map((a) => a.email);
  const save = useSaveRule();
  const add = () =>
    save.mutate({
      enabled: false,
      name: "New automation",
      account: null,
      senders: ["example.com"],
      subjectRegex: null,
      kind: "generic",
      repoId: null,
      projectRepos: {},
      threadTitle: "Mail alerts",
      model: "auto",
    });
  return (
    <div className="space-y-3">
      <p className="text-[12px] leading-relaxed text-muted-foreground">
        When an email from these senders arrives, Dossier sends it to one long-lived agent thread in the chosen repository, so
        an agent can look into it without you copying anything. Several emails from one check are collapsed into a single
        message, and the same issue or deployment is not sent twice within 12 hours. Watched accounts are checked every five
        minutes while an automation is on. Agents never push or merge on their own; their work waits for you in Review.
      </p>
      {rules.isLoading ? (
        <p className="text-[12.5px] text-muted-foreground">Loading…</p>
      ) : (
        <ul className="space-y-3">
          {(rules.data ?? []).map((r) => (
            // Remount when the saved rule changes so the draft starts from it.
            // The on/off switch isn't part of the draft, so flipping it keeps unsaved edits.
            <RuleCard key={`${r.id}:${JSON.stringify({ ...toInput(r), enabled: undefined })}`} rule={r} repos={repos} accounts={accounts} />
          ))}
        </ul>
      )}
      <Button size="sm" variant="outline" disabled={save.isPending} onClick={add}>
        <Plus /> Add automation
      </Button>
    </div>
  );
}
