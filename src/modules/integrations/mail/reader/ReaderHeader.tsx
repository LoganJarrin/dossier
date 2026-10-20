import { Paperclip } from "lucide-react";
import { openExternal } from "@/lib/open";
import type { FullMessage, MailAddress } from "./api";
import { fmtBytes, fmtMailDate } from "./format";

function Recipients({ label, list, account }: { label: string; list: MailAddress[]; account: string }) {
  if (list.length === 0) return null;
  const me = account.toLowerCase();
  const names = list.map((a) => (a.address === me ? "me" : a.name || a.address)).join(", ");
  const full = list.map((a) => (a.name && a.name !== a.address ? `${a.name} <${a.address}>` : a.address)).join(", ");
  return (
    <p className="truncate text-muted-foreground" title={full}>
      <span className="text-faint">{label}</span> {names}
    </p>
  );
}

function Attachments({ message }: { message: FullMessage }) {
  if (message.attachments.length === 0) return null;
  return (
    <ul className="flex flex-wrap gap-1.5" aria-label="Attachments">
      {message.attachments.map((a, i) => (
        <li key={`${a.filename}-${i}`}>
          <button
            type="button"
            onClick={() => openExternal(message.link)}
            title={`${a.filename} · open in Gmail to download`}
            className="inline-flex max-w-[260px] items-center gap-1.5 rounded-full border px-2.5 py-0.5 text-[11.5px] text-muted-foreground hover:bg-accent hover:text-foreground"
          >
            <Paperclip className="size-3 shrink-0" />
            <span className="truncate">{a.filename}</span>
            <span className="shrink-0 text-faint tabular">{fmtBytes(a.size)}</span>
          </button>
        </li>
      ))}
    </ul>
  );
}

/** Subject, sender, recipients, date and attachments of the open message. */
export function ReaderHeader({ message, showAccount }: { message: FullMessage; showAccount: boolean }) {
  return (
    <header className="shrink-0 space-y-3 border-b px-6 pt-4 pb-4">
      <h2 className="text-[17px] leading-snug font-semibold text-balance break-words">{message.subject}</h2>
      <div className="flex items-start gap-3 text-[12.5px]">
        <div className="min-w-0 flex-1 space-y-0.5">
          <p className="flex min-w-0 flex-wrap items-baseline gap-x-1.5">
            <span className="text-[13px] font-medium">{message.fromName || message.fromAddr}</span>
            {message.fromAddr && (
              <span className="truncate font-mono text-[11.5px] text-muted-foreground">&lt;{message.fromAddr}&gt;</span>
            )}
          </p>
          <Recipients label="To" list={message.to} account={message.account} />
          <Recipients label="Cc" list={message.cc} account={message.account} />
          {showAccount && <p className="truncate font-mono text-[11px] text-faint">{message.account}</p>}
        </div>
        <time dateTime={message.date} className="shrink-0 pt-px font-mono text-[11.5px] text-muted-foreground tabular">
          {fmtMailDate(message.date)}
        </time>
      </div>
      <Attachments message={message} />
      {message.truncated && (
        <p className="text-[12px] text-muted-foreground">
          This message is very long, so Dossier shows only the first part. Open it in Gmail to read the rest.
        </p>
      )}
    </header>
  );
}
