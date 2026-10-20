import { useState } from "react";
import { ChevronDown, ChevronLeft, ChevronRight, ChevronUp, ExternalLink, XIcon } from "lucide-react";
import { Button } from "@/components/ui/button";
import { openExternal } from "@/lib/open";
import type { InboxRow } from "../api";
import { useMailMessage } from "./api";
import { IconButton, MessageContent } from "./MessageContent";

/** "‹ 2 of 5 ›" for rows that collapse several messages (a sender's newsletters). */
function GroupPager({ index, total, onChange }: { index: number; total: number; onChange: (i: number) => void }) {
  if (total < 2) return null;
  return (
    <div className="flex items-center gap-0.5 text-[12px] text-muted-foreground">
      <IconButton label="Newer message" disabled={index === 0} onClick={() => onChange(index - 1)}>
        <ChevronLeft />
      </IconButton>
      <span className="tabular">
        {index + 1} of {total}
      </span>
      <IconButton label="Older message" disabled={index === total - 1} onClick={() => onChange(index + 1)}>
        <ChevronRight />
      </IconButton>
    </div>
  );
}

/**
 * The open message, fetched from Gmail when shown. For a collapsed row the
 * newest message opens first and the pager steps through the rest. The
 * parent keys this by row, so the pager resets when another row opens.
 */
export function MailReader({
  row,
  showAccount,
  onClose,
  onStep,
  canPrev,
  canNext,
}: {
  row: InboxRow;
  showAccount: boolean;
  onClose: () => void;
  onStep: (delta: 1 | -1) => void;
  canPrev: boolean;
  canNext: boolean;
}) {
  const [index, setIndex] = useState(0);
  const ids = row.messageIds;
  const id = ids[Math.min(index, ids.length - 1)] ?? "";
  // Same cache entry as MessageContent's, so this does not fetch twice.
  const link = useMailMessage(row.account, id).data?.link ?? row.link;

  return (
    <div className="flex h-full min-h-0 flex-col bg-background">
      <div className="flex shrink-0 items-center gap-1 border-b px-3 py-1.5">
        <IconButton label="Previous (K)" disabled={!canPrev} onClick={() => onStep(-1)}>
          <ChevronUp />
        </IconButton>
        <IconButton label="Next (J)" disabled={!canNext} onClick={() => onStep(1)}>
          <ChevronDown />
        </IconButton>
        <GroupPager index={Math.min(index, ids.length - 1)} total={ids.length} onChange={setIndex} />
        <div className="ml-auto flex items-center gap-1">
          <Button size="sm" variant="ghost" onClick={() => openExternal(link)}>
            <ExternalLink /> Open in Gmail
          </Button>
          <IconButton label="Close (Esc)" onClick={onClose}>
            <XIcon />
          </IconButton>
        </div>
      </div>
      <MessageContent
        account={row.account}
        id={id}
        subject={row.subject}
        from={row.fromName}
        link={link}
        showAccount={showAccount}
      />
    </div>
  );
}
