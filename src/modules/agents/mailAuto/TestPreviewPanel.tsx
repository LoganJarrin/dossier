import { X } from "lucide-react";
import { Button } from "@/components/ui/button";
import type { TestPreview } from "./api";

/** The dry run's result: which email, where it would go, and the exact message. */
export function TestPreviewPanel({ preview, onClose }: { preview: TestPreview; onClose: () => void }) {
  return (
    <div className="rounded-md border bg-background/60 p-3">
      <div className="mb-2 flex items-start gap-2">
        <div className="min-w-0 flex-1 space-y-0.5 text-[12px]">
          <p className="micro-label">Dry run · nothing was sent</p>
          {preview.found ? (
            <p className="text-muted-foreground">
              Latest email: <span className="text-foreground">{preview.subject}</span>. It would go to “{preview.threadTitle}”
              {preview.repoName ? ` in ${preview.repoName}` : ""}
              {preview.createsThread ? ", which would be created as a new thread." : ", which already exists, as a follow-up."}
            </p>
          ) : null}
          {preview.note && <p className="text-needs">{preview.note}</p>}
        </div>
        <Button size="icon-sm" variant="ghost" aria-label="Close the dry run" onClick={onClose}>
          <X />
        </Button>
      </div>
      {preview.found && (
        <pre className="max-h-72 overflow-auto whitespace-pre-wrap rounded bg-muted/40 p-3 font-mono text-[11.5px] leading-relaxed">
          {preview.message}
        </pre>
      )}
    </div>
  );
}
