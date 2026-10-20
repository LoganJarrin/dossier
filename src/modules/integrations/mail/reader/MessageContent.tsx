import type { ReactNode } from "react";
import { ExternalLink, RotateCw } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Skeleton } from "@/components/ui/skeleton";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { errorMessage } from "@/lib/ipc";
import { openExternal } from "@/lib/open";
import { useMailMessage } from "./api";
import { MessageBody } from "./MessageBody";
import { ReaderHeader } from "./ReaderHeader";

export function IconButton({
  label,
  onClick,
  disabled,
  children,
}: {
  label: string;
  onClick: () => void;
  disabled?: boolean;
  children: ReactNode;
}) {
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <Button size="icon-sm" variant="ghost" aria-label={label} disabled={disabled} onClick={onClick}>
          {children}
        </Button>
      </TooltipTrigger>
      <TooltipContent>{label}</TooltipContent>
    </Tooltip>
  );
}

export function PendingState({ subject, from }: { subject?: string; from?: string }) {
  return (
    <div aria-busy="true">
      <header className="space-y-3 border-b px-6 pt-4 pb-4">
        {subject ? (
          <h2 className="text-[17px] leading-snug font-semibold text-balance">{subject}</h2>
        ) : (
          <Skeleton className="h-5 w-2/3" />
        )}
        {from && <p className="text-[13px] font-medium">{from}</p>}
      </header>
      <div className="space-y-2.5 px-6 py-5">
        <Skeleton className="h-3.5 w-11/12" />
        <Skeleton className="h-3.5 w-4/5" />
        <Skeleton className="h-3.5 w-3/5" />
        <Skeleton className="mt-5 h-40 w-full" />
      </div>
    </div>
  );
}

/**
 * The message could not be fetched. Retrying is the main action; Gmail is
 * offered only as a clearly labelled last resort.
 */
export function ErrorState({
  error,
  retrying,
  onRetry,
  link,
}: {
  error: unknown;
  retrying: boolean;
  onRetry: () => void;
  link: string | null | undefined;
}) {
  return (
    <div className="space-y-3 px-6 py-8 text-[13px]" role="alert">
      <p className="font-medium">This message could not be loaded.</p>
      <p className="text-muted-foreground">{errorMessage(error)}</p>
      <div className="flex gap-2">
        <Button size="sm" variant="outline" disabled={retrying} onClick={onRetry}>
          <RotateCw className={retrying ? "animate-spin" : undefined} /> Try again
        </Button>
        {link && (
          <Button size="sm" variant="ghost" onClick={() => openExternal(link)}>
            <ExternalLink /> Open in Gmail
          </Button>
        )}
      </div>
    </div>
  );
}

/**
 * One message, fetched from Gmail when shown: a skeleton while it loads, an
 * error with Try again, else the header and the sandboxed body. Shared by the
 * Mail page's reader and the app-wide reader sheet. An empty `id` shows the
 * skeleton (the sheet is still resolving which message to open).
 */
export function MessageContent({
  account,
  id,
  subject,
  from,
  link,
  showAccount,
}: {
  account: string;
  id: string;
  subject?: string;
  from?: string;
  link: string | null | undefined;
  showAccount: boolean;
}) {
  const q = useMailMessage(account, id);
  if (q.isPending) return <PendingState subject={subject} from={from} />;
  if (q.isError) {
    return <ErrorState error={q.error} retrying={q.isFetching} onRetry={() => void q.refetch()} link={link} />;
  }
  return (
    <>
      <ReaderHeader message={q.data} showAccount={showAccount} />
      <MessageBody key={q.data.id} message={q.data} />
    </>
  );
}
