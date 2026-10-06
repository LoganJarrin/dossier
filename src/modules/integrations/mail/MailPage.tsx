import { useCallback, useMemo, useState } from "react";
import { Link } from "react-router";
import { EyeOff, RefreshCw, Sparkles } from "lucide-react";
import { PageHeader } from "@/components/dossier/PageHeader";
import { Button } from "@/components/ui/button";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { Sheet, SheetContent, SheetTitle } from "@/components/ui/sheet";
import { cn } from "@/lib/utils";
import { today } from "@/lib/ipc";
import { useAccounts, useGenerateMailDigest, useMailDigest, useSyncMail } from "../api";

import { useMailSentMarks } from "@/modules/agents/mailAuto/api";
import { DIGEST_FOLDERS, GROUP_FALLBACK, useDismissMail, useInbox, type InboxRow } from "./api";
import { DigestView } from "./DigestView";
import { FolderRail, type Selection } from "./FolderRail";
import { MailList } from "./MailList";
import { MailReader } from "./reader/MailReader";
import { useMediaQuery, useReaderKeys } from "./reader/useReaderKeys";
import { timeAgo } from "@/lib/format";

const ALL = "__all";
/** Wide enough for the list and the reader side by side; narrower windows open the reader in a sheet. */
const SPLIT_QUERY = "(min-width: 1400px)";

function DigestCard({ showAccount }: { showAccount: boolean }) {
  const day = today();
  const stored = useMailDigest(day).data;
  return (
    <section className="rounded-lg border bg-card/60 p-4">
      <header className="mb-3 flex flex-wrap items-baseline gap-x-2 text-[12.5px]">
        <span className="font-medium">Digest</span>
        <span className="text-muted-foreground">
          Important and School only
          {stored &&
            ` · ${stored.day === day ? "today" : stored.day} · written ${timeAgo(stored.data.generatedAt)} · ${stored.data.messageCount} messages`}
        </span>
      </header>
      {stored ? (
        <DigestView digest={stored.data} showAccount={showAccount} />
      ) : (
        <p className="text-[12.5px] text-muted-foreground">
          The digest is written every morning at 7:00. Choose “Regenerate digest” to write one now.
        </p>
      )}
    </section>
  );
}

/** Hide every visible row of the folder in Dossier, one call per account. */
function HideAll({ rows }: { rows: InboxRow[] }) {
  const dismiss = useDismissMail();
  const byAccount = useMemo(() => {
    const m = new Map<string, string[]>();
    for (const r of rows) m.set(r.account, [...(m.get(r.account) ?? []), ...r.messageIds]);
    return [...m.entries()];
  }, [rows]);
  if (rows.length === 0) return null;
  return (
    <Button
      size="sm"
      variant="ghost"
      disabled={dismiss.isPending}
      onClick={() => byAccount.forEach(([account, messageIds]) => dismiss.mutate({ account, messageIds }))}
    >
      <EyeOff /> Hide all
    </Button>
  );
}

function AccountSelect({ value, onChange, emails }: { value: string; onChange: (v: string) => void; emails: string[] }) {
  return (
    <Select value={value} onValueChange={onChange}>
      <SelectTrigger size="sm" className="w-56">
        <SelectValue />
      </SelectTrigger>
      <SelectContent>
        <SelectItem value={ALL}>All accounts</SelectItem>
        {emails.map((e) => (
          <SelectItem key={e} value={e}>
            {e}
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  );
}

export function MailPage() {
  const day = today();
  const accounts = useAccounts().data ?? [];
  const inbox = useInbox();
  const generate = useGenerateMailDigest();
  const sync = useSyncMail();
  const [account, setAccount] = useState(ALL);
  const [selection, setSelection] = useState<Selection>({ folder: "important", group: null });
  const [open, setOpen] = useState<InboxRow | null>(null);
  const wide = useMediaQuery(SPLIT_QUERY);

  const mailAccounts = accounts.filter((a) => a.mailEnabled);
  const folders = inbox.data?.folders ?? [];
  const folder = folders.find((f) => f.id === selection.folder);
  const marks = useMailSentMarks();
  const rows = useMemo(() => {
    // A folder shows the mail of the folders nested in it (Dev & services → GitHub).
    const nested = new Set(folders.filter((f) => f.parent === selection.folder).map((f) => f.id));
    const inFolder = (r: InboxRow) =>
      selection.group === null
        ? r.folder === selection.folder || nested.has(r.folder)
        : r.folder === selection.folder && (r.group ?? GROUP_FALLBACK[r.folder] ?? "") === selection.group;
    return (inbox.data?.rows ?? []).filter((r) => inFolder(r) && (account === ALL || r.account === account));
  }, [inbox.data, folders, selection, account]);
  const multi = mailAccounts.length > 1;
  const title = selection.group ?? folder?.name ?? "Mail";
  const showAccount = multi && account === ALL;

  const openIndex = open ? rows.findIndex((r) => r.key === open.key) : -1;
  const close = useCallback(() => setOpen(null), []);
  const step = useCallback(
    (delta: 1 | -1) =>
      setOpen((cur) => {
        if (!cur) return cur;
        const i = rows.findIndex((r) => r.key === cur.key);
        // The open message left the list (hidden, refiled): stay on it rather than jump to the top.
        return i === -1 ? cur : (rows[i + delta] ?? cur);
      }),
    [rows],
  );
  useReaderKeys(open !== null, step, close);
  const choose = (next: Selection) => {
    setSelection(next);
    setOpen(null);
  };
  const chooseAccount = (next: string) => {
    setAccount(next);
    setOpen(null);
  };
  const split = wide && open !== null;
  const reader = open && (
    <MailReader
      key={open.key}
      row={open}
      showAccount={multi}
      onClose={close}
      onStep={step}
      canPrev={openIndex > 0}
      canNext={openIndex !== -1 && openIndex < rows.length - 1}
    />
  );

  return (
    <div className="flex h-full flex-col">
      <PageHeader
        title="Mail"
        description="Unread mail from the last three days, filed into folders"
        actions={
          <>
            <Button size="sm" variant="outline" disabled={sync.isPending} onClick={() => sync.mutate(undefined)}>
              <RefreshCw className={sync.isPending ? "animate-spin" : undefined} /> Refresh
            </Button>
            <Button size="sm" disabled={generate.isPending || mailAccounts.length === 0} onClick={() => generate.mutate(day)}>
              <Sparkles /> {generate.isPending ? "Writing…" : "Regenerate digest"}
            </Button>
          </>
        }
      />
      {mailAccounts.length === 0 ? (
        <p className="mx-auto max-w-[620px] px-6 py-8 text-[13px] text-muted-foreground">
          No account has mail turned on. Connect a Google account in{" "}
          <Link to="/settings" className="text-foreground underline underline-offset-4">
            Settings
          </Link>{" "}
          and Dossier will read the sender, subject and preview line of your unread mail. A message's full text is
          fetched only when you open it, and it is never saved.
        </p>
      ) : (
        <div className="flex min-h-0 flex-1">
          <aside className="w-56 shrink-0 overflow-y-auto border-r">
            <FolderRail folders={folders} selection={selection} onSelect={choose} />
          </aside>
          <main
            className={cn(
              "min-w-0 overflow-y-auto",
              split ? "w-[38%] max-w-[440px] min-w-[300px] shrink-0 border-r" : "flex-1",
            )}
          >
            <div className={cn("mx-auto w-full space-y-6 py-6", split ? "px-4" : "max-w-[860px] px-6")}>
              {DIGEST_FOLDERS.includes(selection.folder) && selection.group === null && (
                <DigestCard showAccount={multi} />
              )}
              <section>
                <div className="mb-2 flex items-center gap-2">
                  <h2 className="micro-label">{title}</h2>
                  <span className="text-[12px] text-faint tabular">{rows.reduce((n, r) => n + r.count, 0)}</span>
                  <div className="ml-auto flex items-center gap-2">
                    <HideAll rows={rows} />
                    {multi && (
                      <AccountSelect value={account} onChange={chooseAccount} emails={mailAccounts.map((a) => a.email)} />
                    )}
                  </div>
                </div>
                <MailList
                  rows={rows}
                  marks={marks}
                  showAccount={showAccount}
                  loading={inbox.isLoading}
                  empty={`Nothing unread in ${title} from the last three days.`}
                  activeKey={open?.key ?? null}
                  onOpen={setOpen}
                />
                <p className="mt-2 text-[12px] text-faint">
                  Opening a message reads it from Gmail without marking it read. Hiding a message only removes it from
                  Dossier, and it stays unread in Gmail. Rules and custom folders are in Settings under Mail folders.
                </p>
              </section>
            </div>
          </main>
          {split && (
            <section aria-label="Message" className="min-w-0 flex-1">
              {reader}
            </section>
          )}
        </div>
      )}
      {!wide && (
        <Sheet open={open !== null} onOpenChange={(o) => !o && close()}>
          <SheetContent
            side="right"
            showCloseButton={false}
            aria-describedby={undefined}
            className="gap-0 p-0 data-[side=right]:w-[92vw] data-[side=right]:sm:max-w-[760px]"
          >
            <SheetTitle className="sr-only">{open?.subject ?? "Message"}</SheetTitle>
            {reader}
          </SheetContent>
        </Sheet>
      )}
    </div>
  );
}
