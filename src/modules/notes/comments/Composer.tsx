import { useState, type KeyboardEvent } from "react";
import { ArrowUp } from "lucide-react";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";
import { AnchorChip } from "./AnchorChip";
import type { CommentAnchor } from "./api";

interface ComposerProps {
  placeholder?: string;
  anchor?: CommentAnchor | null;
  initial?: string;
  autoFocus?: boolean;
  busy?: boolean;
  submitLabel?: string;
  onSubmit: (body: string) => Promise<unknown> | void;
  onCancel?: () => void;
  className?: string;
}

/** Comment text box: ⌘↵ / Ctrl↵ sends, Esc cancels. Body is markdown. */
export function Composer({
  placeholder = "Add a comment…",
  anchor,
  initial = "",
  autoFocus,
  busy,
  submitLabel,
  onSubmit,
  onCancel,
  className,
}: ComposerProps) {
  const [body, setBody] = useState(initial);
  const canSend = body.trim().length > 0 && !busy;

  const send = async () => {
    if (!canSend) return;
    try {
      await onSubmit(body);
      setBody("");
    } catch {
      /* the caller shows the error; keep the draft */
    }
  };

  const onKeyDown = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) {
      e.preventDefault();
      void send();
    } else if (e.key === "Escape" && onCancel) {
      e.preventDefault();
      onCancel();
    }
  };

  return (
    <div
      className={cn(
        "rounded-lg border bg-card focus-within:border-ring/60 focus-within:ring-2 focus-within:ring-ring/20",
        className,
      )}
    >
      {anchor && (
        <div className="px-2.5 pt-2">
          <AnchorChip anchor={anchor} />
        </div>
      )}
      <textarea
        value={body}
        onChange={(e) => setBody(e.target.value)}
        onKeyDown={onKeyDown}
        placeholder={placeholder}
        autoFocus={autoFocus}
        rows={2}
        className="block field-sizing-content max-h-60 min-h-[52px] w-full resize-none bg-transparent px-2.5 py-2 text-[13px] outline-none placeholder:text-muted-foreground"
      />
      <div className="flex items-center gap-2 px-2 pb-2">
        <span className="text-[11px] text-faint">Markdown · ⌘↵ to send</span>
        <div className="ml-auto flex items-center gap-1.5">
          {onCancel && (
            <Button variant="ghost" size="xs" onClick={onCancel}>
              Cancel
            </Button>
          )}
          {submitLabel ? (
            <Button size="xs" disabled={!canSend} onClick={() => void send()}>
              {submitLabel}
            </Button>
          ) : (
            <Button size="icon-xs" disabled={!canSend} onClick={() => void send()} aria-label="Send comment">
              <ArrowUp />
            </Button>
          )}
        </div>
      </div>
    </div>
  );
}
