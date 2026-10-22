import { useEffect, useState } from "react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { errorMessage } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { connectorApi, useConnectorStatus, useGenerateSecret, useStatusMutation, when, type ConnectorStatus } from "./api";

async function copySecret(secret: string | null) {
  if (!secret) {
    toast.error("There is no push secret yet. Generate one first.");
    return;
  }
  try {
    await navigator.clipboard.writeText(secret);
    toast.success("Push secret copied");
  } catch (e) {
    toast.error(errorMessage(e));
  }
}

function SecretRow({ s }: { s: ConnectorStatus }) {
  const generate = useGenerateSecret();
  const [confirming, setConfirming] = useState(false);
  const onGenerate = () => {
    if (s.hasSecret && !confirming) {
      setConfirming(true);
      return;
    }
    setConfirming(false);
    generate.mutate(undefined, { onSuccess: (secret) => void copySecret(secret) });
  };
  const onCopy = () => {
    connectorApi
      .revealSecret()
      .then(copySecret)
      .catch((e) => toast.error(errorMessage(e)));
  };
  return (
    <div>
      <span className="micro-label mb-1 block">Push secret</span>
      <div className="flex flex-wrap items-center gap-2">
        <span className="text-foreground">{s.hasSecret ? "Saved in the keychain" : "Not set"}</span>
        <div className="ml-auto flex items-center gap-2">
          {s.hasSecret && (
            <Button size="sm" variant="outline" onClick={onCopy}>
              Copy secret
            </Button>
          )}
          <Button size="sm" variant="outline" disabled={generate.isPending} onClick={onGenerate}>
            {confirming ? "Replace the secret?" : s.hasSecret ? "Generate new" : "Generate"}
          </Button>
        </div>
      </div>
      <p className="mt-1 text-[11.5px] text-muted-foreground">
        Dossier copies the secret when it creates one. Set it as DOSSIER_PUSH_SECRET in your Vercel project, because the
        connector accepts data only when the secret matches. A new secret stops pushes until Vercel has it too.
      </p>
      {generate.error && <p className="mt-1 text-[11.5px] text-failed">{errorMessage(generate.error)}</p>}
    </div>
  );
}

function LastPushLine({ s }: { s: ConnectorStatus }) {
  if (s.pushing) return <span className="text-running">Pushing…</span>;
  if (!s.lastPush) return <span className="text-muted-foreground">Nothing has been sent yet.</span>;
  return (
    <span className={cn(s.lastPush.ok ? "text-foreground" : "text-failed")}>
      {when(s.lastPush.at)}. {s.lastPush.message}
    </span>
  );
}

/** Settings → "Claude connector". */
export function ConnectorSettings() {
  const q = useConnectorStatus();
  const save = useStatusMutation((a: { enabled: boolean; endpoint: string }) => connectorApi.set(a.enabled, a.endpoint));
  const push = useStatusMutation((_: void) => connectorApi.pushNow());
  const [draft, setDraft] = useState("");
  const saved = q.data?.endpoint ?? "";
  useEffect(() => setDraft(saved), [saved]);

  if (q.isError) return <p className="text-[12.5px] text-failed">{errorMessage(q.error)}</p>;
  if (!q.data) return null;
  const s = q.data;
  const dirty = draft.trim().replace(/\/+$/, "") !== s.endpoint;
  const ready = s.enabled && s.endpoint !== "" && s.hasSecret;

  return (
    <div className="space-y-5 text-[12.5px]">
      <p className="text-muted-foreground">
        When this is on, Dossier copies your study and calendar data to your private Dossier connector on Vercel, so a
        claude.ai chat that has the connector added can read it. The copy is read-only, so nothing a chat does can change
        anything in Dossier. Mail, notes, agents, training and your accounts are never included, and calendars are shared
        by name only.
      </p>

      <label className="flex items-start justify-between gap-6">
        <span>
          <span className="block text-foreground">Publish to my connector</span>
          <span className="mt-0.5 block text-[11.5px] text-muted-foreground">
            Dossier sends a fresh copy shortly after launch, every 15 minutes, and about half a minute after your study or
            calendar data changes. It only sends when something changed, and it can only send while Dossier is open.
          </span>
        </span>
        <Switch
          checked={s.enabled}
          disabled={save.isPending}
          onCheckedChange={(v) => save.mutate({ enabled: v, endpoint: s.endpoint })}
        />
      </label>

      <div>
        <span className="micro-label mb-1 block">Connector address</span>
        <div className="flex items-center gap-2">
          <Input
            aria-label="Connector address"
            placeholder="https://your-dossier.vercel.app"
            value={draft}
            onChange={(e) => setDraft(e.target.value)}
            spellCheck={false}
            className="font-mono text-[12.5px]"
          />
          <Button
            size="sm"
            variant="outline"
            disabled={!dirty || save.isPending}
            onClick={() => save.mutate({ enabled: s.enabled, endpoint: draft })}
          >
            Save
          </Button>
        </div>
        {save.error && <p className="mt-1 text-[11.5px] text-failed">{errorMessage(save.error)}</p>}
      </div>

      <SecretRow s={s} />

      <div className="flex flex-wrap items-center gap-x-6 gap-y-2">
        <div>
          <span className="micro-label block">Last push</span>
          <LastPushLine s={s} />
        </div>
        <Button
          className="ml-auto"
          size="sm"
          variant="outline"
          disabled={!ready || s.pushing || push.isPending}
          onClick={() => push.mutate()}
        >
          {push.isPending ? "Pushing…" : "Push now"}
        </Button>
      </div>
      {push.error && <p className="text-[11.5px] text-failed">{errorMessage(push.error)}</p>}
    </div>
  );
}
