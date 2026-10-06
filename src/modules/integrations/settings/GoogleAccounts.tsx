import { useState } from "react";
import { AlertTriangle, Link2, Plus, RefreshCw } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import { SECRETS } from "@/lib/bindings";
import { errorMessage } from "@/lib/ipc";
import { useAccounts, useCalendars, useCancelGoogleConnect, useConnectGoogle, useDisconnectGoogle, useGoogleConnectWaiting, useUpdateAccount, useUpdateCalendar, type AccountPatch, type CalendarInfo, type GoogleAccount } from "../api";
import { useSecretExists } from "@/modules/core/secrets";
import { AnotherBrowserSignIn } from "./AnotherBrowserSignIn";
import { SecretField } from "@/modules/core/SecretField";

/** "Finish signing in" note with a Cancel that ends the wait at once. */
function WaitingNote() {
  const cancel = useCancelGoogleConnect();
  return (
    <span className="flex items-center gap-2 text-[12px] text-muted-foreground">
      Finish signing in in your browser. This waits up to five minutes.
      <Button size="xs" variant="ghost" disabled={cancel.isPending} onClick={() => cancel.mutate()}>
        Cancel
      </Button>
    </span>
  );
}

function Toggle({ label, checked, onChange }: { label: string; checked: boolean; onChange: (v: boolean) => void }) {
  return (
    <label className="flex items-center gap-2 text-[12.5px] text-muted-foreground">
      <Switch size="sm" checked={checked} onCheckedChange={onChange} />
      {label}
    </label>
  );
}

function ColorInput({ value, onChange, label }: { value: string; onChange: (v: string) => void; label: string }) {
  return (
    <input
      type="color"
      aria-label={label}
      value={value}
      onChange={(e) => onChange(e.target.value)}
      className="size-4 shrink-0 cursor-pointer rounded border-0 bg-transparent p-0"
    />
  );
}

function CalendarRow({ cal, fallback }: { cal: CalendarInfo; fallback: string }) {
  const update = useUpdateCalendar();
  return (
    <li className="flex items-center gap-2 py-0.5 text-[12.5px]">
      <ColorInput
        label={`Colour for ${cal.name}`}
        value={cal.color ?? fallback}
        onChange={(color) => update.mutate({ account: cal.account, calendarId: cal.calendarId, color })}
      />
      <span className="min-w-0 flex-1 truncate">
        {cal.name}
        {cal.isPrimary && <span className="ml-1.5 text-faint">primary</span>}
      </span>
      <Switch
        size="sm"
        checked={cal.visible}
        onCheckedChange={(visible) => update.mutate({ account: cal.account, calendarId: cal.calendarId, visible })}
        aria-label={`Show ${cal.name}`}
      />
    </li>
  );
}

function AccountCard({ account, calendars }: { account: GoogleAccount; calendars: CalendarInfo[] }) {
  const update = useUpdateAccount();
  const disconnect = useDisconnectGoogle();
  const reconnect = useConnectGoogle();
  const waiting = useGoogleConnectWaiting().data === true;
  const patch = (p: AccountPatch) => update.mutate({ email: account.email, ...p });

  return (
    <div className="rounded-lg border p-3">
      <div className="flex items-center gap-2">
        <ColorInput label={`Colour for ${account.email}`} value={account.color} onChange={(color) => patch({ color })} />
        <span className="min-w-0 flex-1 truncate text-[13px] font-medium">{account.email}</span>
        {account.needsReauth && (
          <span className="shrink-0 rounded border px-1 text-[10.5px] text-needs">needs sign-in</span>
        )}
        {account.needsReauth && (
          <Button
            size="xs"
            variant="outline"
            disabled={reconnect.isPending || waiting}
            onClick={() => reconnect.mutate(account.email)}
            title="Sign in to this Google account again. Your calendar and mail settings are kept."
          >
            <RefreshCw /> Reconnect
          </Button>
        )}
        <Button
          size="xs"
          variant="ghost"
          disabled={disconnect.isPending}
          onClick={() => {
            if (window.confirm(`Disconnect ${account.email}? Dossier will revoke its access and forget its data.`)) {
              disconnect.mutate(account.email);
            }
          }}
        >
          Disconnect
        </Button>
      </div>
      {account.lastError && (
        <p className="mt-2 flex items-start gap-1.5 text-[12px] text-failed">
          <AlertTriangle className="mt-0.5 size-3.5 shrink-0" />
          <span>
            {account.lastError}
            {account.needsReauth && " Your settings are kept; use Reconnect to sign in again."}
          </span>
        </p>
      )}
      {!account.needsReauth && !account.canWriteCalendar && (
        <div className="mt-2 flex items-center gap-2 text-[12px] text-needs">
          <span className="min-w-0 flex-1">
            This account was connected before Dossier could write to its own calendar.
          </span>
          <Button
            size="xs"
            variant="outline"
            disabled={reconnect.isPending}
            onClick={() => reconnect.mutate(account.email)}
            title="Sign in again and allow Dossier to create its own calendar. Your settings are kept."
          >
            <RefreshCw /> Reconnect to allow writing study blocks
          </Button>
        </div>
      )}
      {reconnect.isPending && (
        <div className="mt-2">
          <WaitingNote />
        </div>
      )}
      <div className="mt-2.5 flex flex-wrap gap-x-5 gap-y-2">
        <Toggle label="Calendar" checked={account.calendarEnabled} onChange={(v) => patch({ calendarEnabled: v })} />
        <Toggle label="Mail" checked={account.mailEnabled} onChange={(v) => patch({ mailEnabled: v })} />
        <Toggle
          label="AI summaries of mail"
          checked={account.mailAiEnabled}
          onChange={(v) => patch({ mailAiEnabled: v })}
        />
      </div>
      {account.calendarEnabled && calendars.length > 0 && (
        <ul className="mt-2.5 border-t pt-2">
          {calendars.map((c) => (
            <CalendarRow key={c.calendarId} cal={c} fallback={account.color} />
          ))}
        </ul>
      )}
    </div>
  );
}

export function GoogleAccounts() {
  const accounts = useAccounts().data ?? [];
  const calendars = useCalendars().data ?? [];
  const connect = useConnectGoogle();
  // Any sign-in in progress, from this screen or another; only one can run.
  const waiting = useGoogleConnectWaiting().data === true || connect.isPending;
  const [elsewhere, setElsewhere] = useState(false);
  const id = useSecretExists(SECRETS.googleClientId);
  const secret = useSecretExists(SECRETS.googleClientSecret);
  const ready = id.data === true && secret.data === true;
  const keychainProblem = id.error ?? secret.error;

  return (
    <div className="space-y-4">
      <div className="space-y-2">
        <p className="text-[12.5px] leading-relaxed text-muted-foreground">
          Dossier signs in with your own Google OAuth client, so nothing passes through a third party. In the Google
          Cloud console, create a project, enable the Google Calendar API, the Gmail API and the Google Drive API, and configure the OAuth
          consent screen as an external app that lists your own address as a user. Then create an OAuth client ID of
          type “Desktop app” and paste its client ID and client secret below. Finally, set the consent screen’s
          publishing status to “In production”; while it stays in testing, Google expires the sign-in every seven days.
          You will see an “unverified app” warning the first time, which is expected for a personal client.
        </p>
        <SecretField name={SECRETS.googleClientId} label="Client ID" placeholder="…apps.googleusercontent.com" />
        <SecretField name={SECRETS.googleClientSecret} label="Client secret" placeholder="GOCSPX-…" />
      </div>

      <div className="space-y-2">
        {accounts.map((a) => (
          <AccountCard key={a.email} account={a} calendars={calendars.filter((c) => c.account === a.email)} />
        ))}
        <div className="flex flex-wrap items-center gap-3">
          <Button size="sm" variant="outline" disabled={!ready || waiting} onClick={() => connect.mutate(undefined)}>
            <Plus /> {accounts.length ? "Connect another Google account" : "Connect a Google account"}
          </Button>
          {!elsewhere && (
            <Button
              size="sm"
              variant="ghost"
              disabled={!ready || waiting}
              onClick={() => setElsewhere(true)}
              title="Get a sign-in link to paste into a browser where your other account, such as your school account, is signed in."
            >
              <Link2 /> Sign in with another browser
            </Button>
          )}
          {waiting && !elsewhere && <WaitingNote />}
          {!ready && !waiting && (
            <span className={`text-[12px] ${keychainProblem ? "text-failed" : "text-faint"}`}>
              {keychainProblem
                ? `The keychain could not be checked, so connecting is paused: ${errorMessage(keychainProblem)}`
                : "Save the client ID and secret first."}
            </span>
          )}
        </div>
        {elsewhere && <AnotherBrowserSignIn ready={ready} onClose={() => setElsewhere(false)} />}
        <p className="text-[12px] text-faint">
          Dossier asks for read-only access to calendars and mail, plus two narrow write permissions: it can create
          calendars of its own and change events only on those (for study blocks), and it can reach only files it
          creates itself in Drive (for backups). It cannot change your other calendars or read your other files.
        </p>
        <p className="text-[12px] text-faint">
          Mail is read as sender, subject and preview line only. With “AI summaries of mail” on, those lines are sent to
          Claude with email addresses and phone numbers removed; with it off, the digest lists messages without AI.
        </p>
      </div>
    </div>
  );
}
