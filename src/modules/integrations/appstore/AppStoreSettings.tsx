import { useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { Check, FileKey } from "lucide-react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Textarea } from "@/components/ui/textarea";
import { ASC_SECRETS } from "@/lib/bindings";
import { errorMessage } from "@/lib/ipc";
import { useSecretExists } from "@/modules/core/secrets";
import { SecretField } from "@/modules/core/SecretField";
import { useAscCheckNow, useAscStatus, useImportAscKey, useRemoveAscKey, useSaveAscKey, useTestAscKey } from "./api";
import { checkedLabel, issuerIdProblem, keyIdProblem, pemProblem } from "./format";

function Instructions() {
  return (
    <div className="space-y-2 text-[12.5px] leading-relaxed text-muted-foreground">
      <p>
        Dossier can watch your apps in App Store Connect and tell you when a version moves into review, is approved or
        is rejected, and when a new build has finished processing. It needs a team API key, which is read-only for
        everything Dossier asks.
      </p>
      <p>
        In App Store Connect, open Users and Access, then Integrations, then App Store Connect API, and create a team key
        with the Developer role. Download the .p8 private key straight away, because Apple only lets you download it
        once. Then copy the Issuer ID from the top of that page and the Key ID from the key’s row, and add all three
        below. The key stays in the macOS keychain and is never shown again, here or anywhere else.
      </p>
    </div>
  );
}

function PrivateKeyField({ saved }: { saved: boolean }) {
  const importKey = useImportAscKey();
  const saveKey = useSaveAscKey();
  const removeKey = useRemoveAscKey();
  const [pasting, setPasting] = useState(false);
  const [pem, setPem] = useState("");
  const [invalid, setInvalid] = useState<string | null>(null);

  const choose = async () => {
    try {
      const path = await open({ multiple: false, directory: false, filters: [{ name: "App Store Connect key", extensions: ["p8"] }] });
      if (typeof path === "string") importKey.mutate(path);
    } catch (e) {
      toast.error(errorMessage(e));
    }
  };

  const savePasted = () => {
    const why = pemProblem(pem);
    setInvalid(why);
    if (why) return;
    saveKey.mutate(pem, {
      onSuccess: () => {
        setPem("");
        setPasting(false);
      },
    });
  };

  return (
    <div className="space-y-2">
      <div className="flex items-center gap-2">
        <span className="w-36 shrink-0 text-[12.5px] text-muted-foreground">Private key (.p8)</span>
        <Button size="sm" variant="outline" onClick={() => void choose()} disabled={importKey.isPending}>
          <FileKey className="size-3.5" /> Choose .p8 file…
        </Button>
        <Button size="sm" variant="ghost" onClick={() => setPasting((p) => !p)}>
          {pasting ? "Cancel" : "Paste instead"}
        </Button>
        {saved && (
          <>
            <span className="flex shrink-0 items-center gap-1 text-[12px] text-done">
              <Check className="size-3.5" /> Saved
            </span>
            <Button size="sm" variant="ghost" onClick={() => removeKey.mutate(undefined)} disabled={removeKey.isPending}>
              Remove
            </Button>
          </>
        )}
      </div>
      {pasting && (
        <div className="ml-38 space-y-1.5">
          <Textarea
            value={pem}
            onChange={(e) => {
              setPem(e.target.value);
              setInvalid(null);
            }}
            spellCheck={false}
            autoComplete="off"
            rows={6}
            placeholder={"-----BEGIN PRIVATE KEY-----\n…\n-----END PRIVATE KEY-----"}
            className="font-mono text-[12px]"
          />
          {invalid && <p className="text-[12px] text-failed">{invalid}</p>}
          <Button size="sm" onClick={savePasted} disabled={!pem.trim() || saveKey.isPending}>
            Save key
          </Button>
        </div>
      )}
    </div>
  );
}

function TestAndCheck({ checkedAt }: { checkedAt: string | null }) {
  const test = useTestAscKey();
  const check = useAscCheckNow();
  const checked = checkedLabel(checkedAt);
  return (
    <div className="space-y-1.5 text-[12px]">
      <div className="flex flex-wrap items-center gap-2">
        <Button size="xs" variant="outline" disabled={test.isPending} onClick={() => test.mutate()}>
          Test key
        </Button>
        <Button size="xs" variant="outline" disabled={check.isPending} onClick={() => check.mutate(undefined)}>
          Check now
        </Button>
        {checked && <span className="text-faint">Last checked {checked}. Dossier checks every 30 minutes.</span>}
      </div>
      {test.isSuccess &&
        (test.data.length === 0 ? (
          <p className="text-needs">The key works, but it cannot see any apps. Check the key’s role and app access.</p>
        ) : (
          <p className="text-done">
            The key can see {test.data.map((a) => `${a.name} (${a.bundleId})`).join(", ")}.
          </p>
        ))}
      {test.isError && <p className="text-failed">{errorMessage(test.error)}</p>}
    </div>
  );
}

/** Settings → Connected accounts → App Store Connect. */
export function AppStoreSettings() {
  const status = useAscStatus();
  // SecretField refreshes these two itself, so readiness follows a save at once.
  const issuerSaved = useSecretExists(ASC_SECRETS.issuerId).data === true;
  const keyIdSaved = useSecretExists(ASC_SECRETS.keyId).data === true;
  const keySaved = status.data?.configured.privateKey === true;
  return (
    <div className="space-y-3">
      <Instructions />
      <SecretField
        name={ASC_SECRETS.issuerId}
        label="Issuer ID"
        placeholder="57246542-96fe-1a63-e053-0824d011072a"
        validate={issuerIdProblem}
        normalize={(v) => v.toLowerCase()}
      />
      <SecretField
        name={ASC_SECRETS.keyId}
        label="Key ID"
        placeholder="2X9R4HXF34"
        validate={keyIdProblem}
        normalize={(v) => v.toUpperCase()}
      />
      <PrivateKeyField saved={keySaved} />
      {status.isError && <p className="text-[12px] text-failed">{errorMessage(status.error)}</p>}
      {issuerSaved && keyIdSaved && keySaved && <TestAndCheck checkedAt={status.data?.checkedAt ?? null} />}
    </div>
  );
}
