import { useCallback, useState } from "react";
import { Check, Copy, Info } from "lucide-react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { errorMessage } from "@/lib/ipc";
import { useCancelGoogleConnect, useConnectGoogleElsewhere, useGoogleConnectLink, useGoogleConnectWaiting, type ConnectLink } from "../api";
import { isPlausibleEmail, linkExpiryLabel, normalizeLoginHint } from "./connectLink";

type ShownLink = { url: string; expires: string };

function CopyLink({ link }: { link: ShownLink }) {
  const [copied, setCopied] = useState(false);
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(link.url);
      setCopied(true);
      toast.success("Sign-in link copied.");
    } catch (e) {
      toast.error(errorMessage(e));
    }
  };
  return (
    <div className="space-y-1.5">
      <div className="flex items-center gap-2">
        <Input
          readOnly
          value={link.url}
          aria-label="Google sign-in link"
          onFocus={(e) => e.currentTarget.select()}
          className="h-7 font-mono text-[11.5px] md:text-[11.5px]"
        />
        <Button size="xs" variant="outline" onClick={() => void copy()}>
          {copied ? <Check /> : <Copy />} {copied ? "Copied" : "Copy"}
        </Button>
      </div>
      <p className="text-[12px] text-muted-foreground">
        Dossier is waiting for you to approve access in the other browser. The link only works on this Mac, and it
        stops working at {link.expires}.
      </p>
    </div>
  );
}

/**
 * Connect a Google account that is signed in to a different browser or profile.
 * The backend skips opening the default browser and emits the consent link; the
 * redirect still lands on 127.0.0.1, so any browser on this Mac can finish it.
 */
export function AnotherBrowserSignIn({ ready, onClose }: { ready: boolean; onClose: () => void }) {
  const connect = useConnectGoogleElsewhere();
  const cancel = useCancelGoogleConnect();
  const [hint, setHint] = useState("");
  // A sign-in started elsewhere (or before this panel was reopened) also counts.
  const waiting = useGoogleConnectWaiting().data === true || connect.isPending;
  const [link, setLink] = useState<ShownLink | null>(null);

  const onLink = useCallback(
    (l: ConnectLink) => setLink({ url: l.url, expires: linkExpiryLabel(new Date(), l.expiresInSecs) }),
    [],
  );
  useGoogleConnectLink(onLink);

  const hintOk = hint.trim() === "" || isPlausibleEmail(hint);
  const start = () => {
    setLink(null);
    connect.mutate(normalizeLoginHint(hint), {
      onSuccess: onClose,
      onSettled: () => setLink(null),
    });
  };
  const close = () => {
    if (connect.isPending) cancel.mutate();
    onClose();
  };

  return (
    <div className="space-y-3 rounded-lg border p-3">
      <p className="text-[12.5px] leading-relaxed text-muted-foreground">
        Use this when the Google account you want, such as your school account, is signed in to a different browser or
        browser profile than your default one. Dossier creates a sign-in link for you to copy and paste into the browser
        where that account is signed in. Approve access there, and Dossier finishes connecting on its own.
      </p>

      <div className="flex flex-wrap items-center gap-2">
        <Input
          type="email"
          value={hint}
          onChange={(e) => setHint(e.target.value)}
          placeholder="School address, for example you@school.edu (optional)"
          aria-label="Google account to sign in"
          aria-invalid={!hintOk}
          disabled={connect.isPending}
          className="h-7 min-w-0 flex-1 text-[12.5px] md:text-[12.5px]"
        />
        {waiting ? (
          <Button size="xs" variant="outline" disabled={cancel.isPending} onClick={() => cancel.mutate()}>
            Cancel sign-in
          </Button>
        ) : (
          <Button size="xs" variant="outline" disabled={!ready || !hintOk} onClick={start}>
            Create sign-in link
          </Button>
        )}
        <Button size="xs" variant="ghost" onClick={close}>
          Close
        </Button>
      </div>
      {!hintOk && <p className="text-[12px] text-failed">That doesn’t look like an email address.</p>}

      {connect.isPending && link && <CopyLink link={link} />}
      {connect.isPending && !link && <p className="text-[12px] text-faint">Creating the sign-in link…</p>}

      <p className="flex items-start gap-1.5 text-[12px] text-faint">
        <Info className="mt-0.5 size-3.5 shrink-0" />
        <span>
          If your school’s Google Workspace admin blocks third-party apps, Google shows “Access blocked” or
          “admin_policy_enforced” instead of the approval page, and the account can’t be connected this way. You can
          still add your school calendar by its iCal address under Subscribe by iCal address below, and you can forward
          your school mail to a personal Gmail account that is connected here.
        </span>
      </p>
    </div>
  );
}
