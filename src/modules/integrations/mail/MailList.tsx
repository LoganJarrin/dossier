import { useEffect, useRef } from "react";
import { Bot, EyeOff, ExternalLink } from "lucide-react";
import type { SentMarks } from "@/modules/agents/mailAuto/api";
import { Button } from "@/components/ui/button";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { cn } from "@/lib/utils";
import { openExternal } from "@/lib/open";
import { fmtTime } from "../lib/time";
import { useDismissMail, type InboxRow } from "./api";
import { plural } from "@/lib/format";

function fmtWhen(isoStr: string) {
  const d = new Date(isoStr);
  const sameDay = d.toDateString() === new Date().toDateString();
  return sameDay ? fmtTime(d) : d.toLocaleDateString(undefined, { month: "short", day: "numeric" });
}

/** Title line: sender for threads, repo · PR for GitHub, sender · count for bulk. */
function Title({ row }: { row: InboxRow }) {
  if (row.grouping === "github") {
    return (
      <span className="flex min-w-0 items-baseline gap-1.5">
        <span className="truncate font-mono text-[12px]">{row.group ?? row.fromName}</span>
        {row.item && <span className="shrink-0 font-mono text-[12px] text-muted-foreground">· {row.item}</span>}
        {row.count > 1 && <span className="shrink-0 text-[12px] text-faint">· {plural(row.count, "update", "updates")}</span>}
      </span>
    );
  }
  return (
    <span className="flex min-w-0 items-baseline gap-1.5">
      <span className="truncate font-medium">{row.fromName}</span>
      {row.count > 1 && (
        <span className="shrink-0 text-[12px] text-faint tabular">
          · {row.grouping === "sender" ? plural(row.count, "message", "messages") : row.count}
        </span>
      )}
    </span>
  );
}

/** "sent to Sentry Errors": the row went to a mail automation's agent thread. */
function SentChip({ row, marks }: { row: InboxRow; marks: SentMarks }) {
  const mark = row.messageIds.map((id) => marks.get(`${row.account}|${id}`)).find(Boolean);
  if (!mark) return null;
  return (
    <span className="mt-1 inline-flex max-w-full items-center gap-1 rounded-full border px-2 py-px text-[11px] text-muted-foreground">
      <Bot className="size-3 shrink-0" />
      <span className="truncate">sent to {mark.threadTitle ?? mark.ruleName}</span>
    </span>
  );
}

type RowProps = {
  row: InboxRow;
  showAccount: boolean;
  full: boolean;
  marks: SentMarks;
  active: boolean;
  onOpen: (row: InboxRow) => void;
};

function Row({ row, showAccount, full, marks, active, onOpen }: RowProps) {
  const dismiss = useDismissMail();
  const ref = useRef<HTMLLIElement>(null);
  useEffect(() => {
    if (active) ref.current?.scrollIntoView({ block: "nearest" });
  }, [active]);
  return (
    <li ref={ref} className="group relative border-t first:border-t-0">
      <button
        type="button"
        onClick={() => onOpen(row)}
        aria-current={active ? "true" : undefined}
        className={cn(
          "grid w-full grid-cols-[minmax(0,1fr)_auto] gap-x-4 px-4 py-2.5 text-left text-[13px] hover:bg-accent/60",
          active && "bg-accent hover:bg-accent",
        )}
      >
        <span className="min-w-0">
          <Title row={row} />
          <span className={cn("block truncate", row.grouping === "github" ? "text-foreground" : "text-foreground/90")}>
            {row.subject}
          </span>
          {full && row.snippet && <span className="block truncate text-[12.5px] text-muted-foreground">{row.snippet}</span>}
          {showAccount && <span className="block truncate font-mono text-[11px] text-faint">{row.account}</span>}
          <SentChip row={row} marks={marks} />
        </span>
        <span className="pt-px font-mono text-[11.5px] text-muted-foreground tabular group-focus-within:invisible group-hover:invisible">
          {fmtWhen(row.date)}
        </span>
      </button>
      <div className="absolute top-2 right-3 hidden items-center gap-0.5 group-focus-within:flex group-hover:flex">
        <Tooltip>
          <TooltipTrigger asChild>
            <Button size="icon-sm" variant="ghost" aria-label="Open in Gmail" onClick={() => openExternal(row.link)}>
              <ExternalLink />
            </Button>
          </TooltipTrigger>
          <TooltipContent>Open in Gmail</TooltipContent>
        </Tooltip>
        <Tooltip>
          <TooltipTrigger asChild>
            <Button
              size="icon-sm"
              variant="ghost"
              aria-label="Hide in Dossier"
              disabled={dismiss.isPending}
              onClick={() => dismiss.mutate({ account: row.account, messageIds: row.messageIds })}
            >
              <EyeOff />
            </Button>
          </TooltipTrigger>
          <TooltipContent>Hide in Dossier (stays unread in Gmail)</TooltipContent>
        </Tooltip>
      </div>
    </li>
  );
}

/**
 * One folder's rows. Thread folders show a snippet line; bulk folders show
 * counts. Clicking a row opens it in the reader; the hover button opens Gmail.
 */
export function MailList({
  rows,
  marks,
  showAccount,
  loading,
  empty,
  activeKey,
  onOpen,
}: {
  rows: InboxRow[];
  marks: SentMarks;
  showAccount: boolean;
  loading: boolean;
  empty: string;
  activeKey: string | null;
  onOpen: (row: InboxRow) => void;
}) {
  if (rows.length === 0) {
    return (
      <p className="rounded-lg border px-4 py-8 text-center text-[12.5px] text-muted-foreground">
        {loading ? "Loading…" : empty}
      </p>
    );
  }
  return (
    <ul className="overflow-hidden rounded-lg border bg-card/40">
      {rows.map((r) => (
        <Row
          key={r.key}
          row={r}
          showAccount={showAccount}
          full={r.grouping !== "sender"}
          marks={marks}
          active={r.key === activeKey}
          onOpen={onOpen}
        />
      ))}
    </ul>
  );
}
