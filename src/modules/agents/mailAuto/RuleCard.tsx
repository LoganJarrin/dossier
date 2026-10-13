import { useState, type ReactNode } from "react";
import { ExternalLink, FlaskConical, Trash2 } from "lucide-react";
import { useNavigate } from "react-router";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { Switch } from "@/components/ui/switch";
import { MODELS, normaliseModel, type Repo } from "../api";

import { KIND_LABELS, toInput, useDeleteRule, useSaveRule, useSetRuleEnabled, useTestRule, type AutomationKind, type MailRule, type MailRuleInput } from "./api";
import { ProjectMap } from "./ProjectMap";
import { RepoPicker } from "./RepoPicker";
import { TestPreviewPanel } from "./TestPreviewPanel";
import { timeAgo } from "@/lib/format";

const ANY_ACCOUNT = "__any__";

function Field({ label, children, hint }: { label: string; children: ReactNode; hint?: string }) {
  return (
    <label className="block text-[12.5px]">
      <span className="micro-label mb-1 block">{label}</span>
      {children}
      {hint && <span className="mt-1 block text-[11.5px] text-muted-foreground">{hint}</span>}
    </label>
  );
}

function sameInput(a: MailRuleInput, b: MailRuleInput) {
  return JSON.stringify(a) === JSON.stringify(b);
}

/** One automation: switch, matching, where it goes, its threads and a dry run. */
export function RuleCard({ rule, repos, accounts }: { rule: MailRule; repos: Repo[]; accounts: string[] }) {
  const navigate = useNavigate();
  const saved = toInput(rule);
  const [draft, setDraft] = useState<MailRuleInput>(saved);
  const [senders, setSenders] = useState(rule.senders.join(", "));
  const save = useSaveRule();
  const toggle = useSetRuleEnabled();
  const remove = useDeleteRule();
  const test = useTestRule();
  const set = (patch: Partial<MailRuleInput>) => setDraft((d) => ({ ...d, ...patch }));
  // On/off comes from the switch (saved at once), never from the draft.
  const withSenders: MailRuleInput = { ...draft, enabled: rule.enabled, senders: senders.split(/[,\s]+/).filter(Boolean) };
  const dirty = !sameInput(withSenders, saved);
  const liveThreads = rule.threads.filter((t) => !t.archived);

  return (
    <li className="space-y-3 rounded-lg border bg-card/40 p-4">
      <div className="flex items-center gap-3">
        <Switch
          checked={rule.enabled}
          disabled={toggle.isPending}
          onCheckedChange={(enabled) => toggle.mutate({ id: rule.id, enabled })}
          aria-label={`Turn ${rule.name} ${rule.enabled ? "off" : "on"}`}
        />
        <Input value={draft.name} onChange={(e) => set({ name: e.target.value })} className="h-7 max-w-56 text-[13px] font-medium" />
        <span className="text-[12px] text-muted-foreground">{KIND_LABELS[draft.kind]}</span>
        <span className="ml-auto text-[11.5px] text-faint">
          {rule.lastTriggered ? `Last triggered ${timeAgo(rule.lastTriggered)}` : "Not triggered yet"}
          {rule.sentWeek > 0 && ` · ${rule.sentWeek} this week`}
        </span>
      </div>
      {rule.lastError && <p className="text-[12px] text-failed">Last attempt failed: {rule.lastError}</p>}
      <div className="grid gap-3 sm:grid-cols-2">
        <Field label="Senders" hint="Addresses or domains, separated by commas. A domain covers its subdomains.">
          <Input value={senders} onChange={(e) => setSenders(e.target.value)} className="h-8 font-mono text-[12px]" />
        </Field>
        <Field label="Subject pattern" hint="Optional regular expression the subject must match.">
          <Input
            value={draft.subjectRegex ?? ""}
            onChange={(e) => set({ subjectRegex: e.target.value || null })}
            placeholder="(?i)failed"
            className="h-8 font-mono text-[12px]"
          />
        </Field>
        <Field label="Account">
          <Select value={draft.account ?? ANY_ACCOUNT} onValueChange={(v) => set({ account: v === ANY_ACCOUNT ? null : v })}>
            <SelectTrigger size="sm" className="h-8 w-full text-[12px]"><SelectValue /></SelectTrigger>
            <SelectContent>
              <SelectItem value={ANY_ACCOUNT}>Any connected account</SelectItem>
              {[...new Set([...accounts, ...(draft.account ? [draft.account] : [])])].map((a) => (
                <SelectItem key={a} value={a}>{a}</SelectItem>
              ))}
            </SelectContent>
          </Select>
        </Field>
        <Field label="Kind">
          <Select value={draft.kind} onValueChange={(v) => set({ kind: v as AutomationKind })}>
            <SelectTrigger size="sm" className="h-8 w-full text-[12px]"><SelectValue /></SelectTrigger>
            <SelectContent>
              {(Object.keys(KIND_LABELS) as AutomationKind[]).map((k) => (
                <SelectItem key={k} value={k}>{KIND_LABELS[k]}</SelectItem>
              ))}
            </SelectContent>
          </Select>
        </Field>
        <Field label={draft.kind === "generic" ? "Repository" : "Default repository"}>
          <RepoPicker repos={repos} value={draft.repoId} onChange={(repoId) => set({ repoId })} allowNone={draft.kind !== "generic"} />
        </Field>
        <Field label="Thread title">
          <Input value={draft.threadTitle} onChange={(e) => set({ threadTitle: e.target.value })} className="h-8 text-[12.5px]" />
        </Field>
        <Field label="Model">
          <Select value={draft.model} onValueChange={(v) => set({ model: normaliseModel(v) })}>
            <SelectTrigger size="sm" className="h-8 w-40 text-[12px]"><SelectValue /></SelectTrigger>
            <SelectContent>
              {MODELS.map((m) => <SelectItem key={m.id} value={m.id}>{m.label}</SelectItem>)}
            </SelectContent>
          </Select>
        </Field>
      </div>
      {draft.kind !== "generic" && (
        <ProjectMap kind={draft.kind} value={draft.projectRepos} repos={repos} onChange={(projectRepos) => set({ projectRepos })} />
      )}
      {liveThreads.length > 0 && (
        <div className="flex flex-wrap items-center gap-2 text-[12px]">
          {liveThreads.map((t) => (
            <Button key={t.threadId} size="sm" variant="outline" onClick={() => navigate(`/agents/${t.threadId}`)}>
              <ExternalLink /> Open {t.title}
              {liveThreads.length > 1 && <span className="font-mono text-[11px] text-muted-foreground">{t.repoName}</span>}
            </Button>
          ))}
        </div>
      )}
      <div className="flex flex-wrap items-center gap-2">
        <Button size="sm" disabled={!dirty || save.isPending} onClick={() => save.mutate(withSenders)}>
          Save
        </Button>
        {dirty && (
          <Button size="sm" variant="ghost" onClick={() => { setDraft(saved); setSenders(rule.senders.join(", ")); }}>
            Discard
          </Button>
        )}
        <Button size="sm" variant="outline" disabled={test.isPending} onClick={() => test.mutate(rule.id)}>
          <FlaskConical /> {test.isPending ? "Looking…" : "Test with latest email"}
        </Button>
        <Button
          size="sm"
          variant="ghost"
          className="ml-auto text-muted-foreground"
          disabled={remove.isPending}
          onClick={() => window.confirm(`Remove “${rule.name}”? Its thread stays in Agents.`) && remove.mutate(rule.id)}
        >
          <Trash2 /> Remove
        </Button>
      </div>
      {test.data && <TestPreviewPanel preview={test.data} onClose={() => test.reset()} />}
    </li>
  );
}
