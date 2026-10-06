import type { ReactNode } from "react";
import { useMutation } from "@tanstack/react-query";
import { AlertTriangle, KeyRound } from "lucide-react";
import { Button } from "@/components/ui/button";
import { errorMessage } from "@/lib/ipc";
import { useJobStatus } from "../api";
import { useSecretExists, useSecretsHealth } from "@/modules/core/secrets";
import { AppStoreSettings } from "../appstore/AppStoreSettings";
import { GoogleAccounts } from "./GoogleAccounts";
import { IcsSubscriptions } from "./IcsSubscriptions";
import { MailFolders } from "./MailFolders";
import { NewsSources } from "./NewsSources";
import { SecretField } from "@/modules/core/SecretField";
import { commands, SECRETS } from "@/lib/bindings";

function Block({ title, children }: { title: string; children: ReactNode }) {
  return (
    <div className="space-y-3">
      <h3 className="text-[13px] font-medium">{title}</h3>
      {children}
    </div>
  );
}

/**
 * One-line keychain status from `secrets_health`. A failing line is the first
 * thing to look at when logins seem to vanish after a rebuild.
 */
function KeychainHealth() {
  const health = useSecretsHealth();
  const ok = health.data?.ok === true;
  const text = health.isPending
    ? "Checking the keychain…"
    : health.isError
      ? errorMessage(health.error)
      : health.data?.message ?? "";
  return (
    <div className="flex items-start gap-2 text-[12px]">
      <KeyRound className={`mt-0.5 size-3.5 shrink-0 ${ok ? "text-done" : health.isPending ? "text-faint" : "text-failed"}`} />
      <span className={`min-w-0 flex-1 ${ok ? "text-muted-foreground" : health.isPending ? "text-faint" : "text-failed"}`}>
        Keychain: {text}
      </span>
      <Button size="xs" variant="ghost" disabled={health.isFetching} onClick={() => void health.refetch()}>
        Recheck
      </Button>
    </div>
  );
}

const JOB_LABELS: Record<string, string> = {
  calendar: "calendar sync",
  mail: "mail sync",
  mail_digest: "mail digest",
  news: "news refresh",
  news_briefing: "AI briefing",
  ics: "iCal subscription refresh",
  appstore: "App Store Connect check",
};

/** Errors from the last background run of each job, so nothing fails silently. */
function SyncErrors() {
  const failed = (useJobStatus().data?.jobs ?? []).filter((j) => j.error);
  if (failed.length === 0) return null;
  return (
    <ul className="space-y-1">
      {failed.map((j) => (
        <li key={j.kind} className="flex items-start gap-1.5 text-[12px] text-failed">
          <AlertTriangle className="mt-0.5 size-3.5 shrink-0" />
          <span>
            The last {JOB_LABELS[j.kind] ?? j.kind} failed: {j.error}
          </span>
        </li>
      ))}
    </ul>
  );
}

function CalcomCheck() {
  const saved = useSecretExists(SECRETS.calcom).data === true;
  const check = useMutation({ mutationFn: () => commands.integrationsCalcomCheck() });
  if (!saved) return null;
  return (
    <div className="flex items-center gap-2 text-[12px]">
      <Button size="xs" variant="outline" disabled={check.isPending} onClick={() => check.mutate()}>
        Test key
      </Button>
      {check.isSuccess && <span className="text-done">Connected as {check.data ?? "unknown"}.</span>}
      {check.isError && <span className="text-failed">{errorMessage(check.error)}</span>}
    </div>
  );
}

function SentryCheck() {
  const saved = useSecretExists(SECRETS.sentry).data === true;
  const check = useMutation({ mutationFn: () => commands.agentsMailSentryCheck() });
  if (!saved) return null;
  return (
    <div className="flex items-center gap-2 text-[12px]">
      <Button size="xs" variant="outline" disabled={check.isPending} onClick={() => check.mutate()}>
        Test token
      </Button>
      {check.isSuccess && <span className="text-done">Can read {check.data}.</span>}
      {check.isError && <span className="text-failed">{errorMessage(check.error)}</span>}
    </div>
  );
}

/** Settings → Connected accounts. */
export function ConnectedAccounts() {
  return (
    <div className="space-y-8">
      <div className="space-y-2">
        <KeychainHealth />
        <SyncErrors />
      </div>

      <Block title="Google">
        <GoogleAccounts />
      </Block>

      <Block title="Mail folders">
        <MailFolders />
      </Block>

      <Block title="Subscribe by iCal address">
        <IcsSubscriptions />
      </Block>

      <Block title="Cal.com">
        <p className="text-[12.5px] leading-relaxed text-muted-foreground">
          Create an API key in Cal.com under Settings → Developer → API keys and paste it here. Upcoming bookings then
          appear in the calendar next to your Google events, marked as Cal.com.
        </p>
        <SecretField name={SECRETS.calcom} label="API key" placeholder="cal_live_…" />
        <CalcomCheck />
        <p className="text-[12px] text-faint">
          About “Cal.ai”: Cal.com’s AI phone agent has no separate API, so its calls show up here as ordinary Cal.com
          bookings. Cal AI, the calorie-tracking app, has no API at all; it can only reach Dossier later through an Apple
          Health export.
        </p>
      </Block>

      <Block title="Sentry">
        <p className="text-[12.5px] leading-relaxed text-muted-foreground">
          With a token, Sentry mail automations attach each issue’s latest stack trace, tags and breadcrumbs to the
          agent’s message, so the agent works from the crash itself rather than the email. Create a personal token in
          Sentry under User settings → Personal Tokens with only the org:read, project:read and event:read scopes. The
          token stays in the keychain; agents never see it.
        </p>
        <SecretField name={SECRETS.sentry} label="Auth token" placeholder="sntryu_…" />
        <SentryCheck />
      </Block>

      <Block title="App Store Connect">
        <AppStoreSettings />
      </Block>

      <Block title="Claude">
        <p className="text-[12.5px] leading-relaxed text-muted-foreground">
          The mail digest and the AI briefing are written by Claude. An Anthropic API key is optional: without one,
          Dossier uses your Claude subscription through the Claude Code CLI on this computer, which needs `claude` to be
          installed and signed in. With a key, requests go straight to the Anthropic API and are billed to that key.
        </p>
        <SecretField name={SECRETS.anthropic} label="Anthropic API key" placeholder="sk-ant-…" />
      </Block>

      <Block title="AI news sources">
        <NewsSources />
      </Block>
    </div>
  );
}
