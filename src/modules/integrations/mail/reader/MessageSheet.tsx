import { ExternalLink, XIcon } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Sheet, SheetContent, SheetTitle } from "@/components/ui/sheet";
import { useAccounts } from "../../api";
import { openExternal } from "@/lib/open";
import { useMailMessage, useResolvedMessageId } from "./api";
import { ErrorState, IconButton, MessageContent } from "./MessageContent";
import { closeMessage, useMessageSheet } from "./openMessage";
import { targetKey, type MailTarget } from "./target";

/** One email: resolves the message id for thread-only targets, then shows it. */
function SheetReader({ target, showAccount }: { target: MailTarget; showAccount: boolean }) {
  const resolved = useResolvedMessageId(target.account, target.threadId, target.id);
  const id = target.id ?? resolved.data ?? "";
  const link = useMailMessage(target.account, id).data?.link ?? target.link;

  return (
    <div className="flex h-full min-h-0 flex-col bg-background">
      <div className="flex shrink-0 items-center gap-1 border-b px-3 py-1.5">
        <span className="pl-1 text-[12px] text-muted-foreground">Mail</span>
        <div className="ml-auto flex items-center gap-1">
          {link && (
            <Button size="sm" variant="ghost" onClick={() => openExternal(link)}>
              <ExternalLink /> Open in Gmail
            </Button>
          )}
          <IconButton label="Close (Esc)" onClick={closeMessage}>
            <XIcon />
          </IconButton>
        </div>
      </div>
      {resolved.isError ? (
        <ErrorState
          error={resolved.error}
          retrying={resolved.isFetching}
          onRetry={() => void resolved.refetch()}
          link={target.link}
        />
      ) : (
        <MessageContent
          account={target.account}
          id={id}
          subject={target.subject}
          from={target.from}
          link={link}
          showAccount={showAccount}
        />
      )}
    </div>
  );
}

/**
 * The app-wide reader: opens on top of whatever page is showing when
 * `openMessage` is called (digest, Home widget, Daily Brief, ⌘K), so an email
 * never sends the owner to the browser. Esc or the close button dismisses it.
 */
export function MessageSheet() {
  const target = useMessageSheet((s) => s.target);
  const multi = (useAccounts().data ?? []).filter((a) => a.mailEnabled).length > 1;
  return (
    <Sheet open={target !== null} onOpenChange={(o) => !o && closeMessage()}>
      <SheetContent
        side="right"
        showCloseButton={false}
        aria-describedby={undefined}
        className="gap-0 p-0 data-[side=right]:w-[92vw] data-[side=right]:sm:max-w-[760px]"
      >
        <SheetTitle className="sr-only">{target?.subject ?? "Message"}</SheetTitle>
        {target && <SheetReader key={targetKey(target)} target={target} showAccount={multi} />}
      </SheetContent>
    </Sheet>
  );
}
