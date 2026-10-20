import { useMemo, useState, type ReactNode } from "react";
import { FileText, ImageIcon } from "lucide-react";
import { Button } from "@/components/ui/button";
import { openExternal } from "@/lib/open";
import type { FullMessage } from "./api";
import { buildSrcDoc } from "./emailDoc";
import { hasRemoteContent, splitLinks } from "./format";

/** A slim strip above the body for image and format controls. */
function BodyBar({ children, note }: { children: ReactNode; note?: string }) {
  return (
    <div className="flex shrink-0 items-center gap-2 border-b px-6 py-1.5 text-[12px] text-muted-foreground">
      <span className="min-w-0 flex-1 truncate">{note}</span>
      {children}
    </div>
  );
}

/**
 * Email HTML in a sandboxed iframe: no scripts, no same-origin access, links
 * open in the browser (see emailDoc.ts). It fills the pane and scrolls
 * inside; the white "paper" keeps mail readable in dark mode.
 */
function HtmlBody({ html, title, toggle }: { html: string; title: string; toggle?: ReactNode }) {
  const remote = useMemo(() => hasRemoteContent(html), [html]);
  const [allowRemote, setAllowRemote] = useState(false);
  const srcDoc = useMemo(() => buildSrcDoc(html, allowRemote), [html, allowRemote]);
  const blocked = remote && !allowRemote;
  return (
    <>
      {(blocked || toggle) && (
        <BodyBar note={blocked ? "Remote images are blocked so the sender cannot tell you opened this." : undefined}>
          {blocked && (
            <Button size="xs" variant="outline" onClick={() => setAllowRemote(true)}>
              <ImageIcon /> Load images
            </Button>
          )}
          {toggle}
        </BodyBar>
      )}
      <div className="flex min-h-0 flex-1 flex-col p-3">
        <div className="flex min-h-0 flex-1 flex-col overflow-hidden rounded-md border bg-white">
          <iframe
            title={title}
            sandbox="allow-popups allow-popups-to-escape-sandbox"
            referrerPolicy="no-referrer"
            srcDoc={srcDoc}
            className="block min-h-0 w-full flex-1 border-0 bg-white"
          />
        </div>
      </div>
    </>
  );
}

/** Plain-text mail: whitespace kept, http(s) links opened in the browser, no HTML. */
function TextBody({ text, toggle }: { text: string; toggle?: ReactNode }) {
  const segments = useMemo(() => splitLinks(text), [text]);
  return (
    <>
      {toggle && <BodyBar>{toggle}</BodyBar>}
      <div className="min-h-0 flex-1 overflow-y-auto px-6 py-5">
        <div className="max-w-[78ch] text-[13.5px] leading-relaxed break-words whitespace-pre-wrap">
          {segments.map((s, i) =>
            s.href ? (
              <a
                key={i}
                href={s.href}
                onClick={(e) => {
                  e.preventDefault();
                  openExternal(s.href);
                }}
                className="break-all text-primary underline underline-offset-2"
              >
                {s.text}
              </a>
            ) : (
              <span key={i}>{s.text}</span>
            ),
          )}
        </div>
      </div>
    </>
  );
}

/** HTML when the message has it, else plain text; a toggle when it has both. */
export function MessageBody({ message }: { message: FullMessage }) {
  const [plain, setPlain] = useState(false);
  const { html, text } = message;
  const toggle =
    html && text ? (
      <Button size="xs" variant="ghost" onClick={() => setPlain((p) => !p)}>
        <FileText /> {plain ? "Formatted" : "Plain text"}
      </Button>
    ) : undefined;
  if (html && !plain) return <HtmlBody html={html} title={message.subject} toggle={toggle} />;
  if (text) return <TextBody text={text} toggle={toggle} />;
  return (
    <p className="px-6 py-6 text-[13px] text-muted-foreground">
      This message has no text Dossier can show. Open it in Gmail to see everything it contains.
    </p>
  );
}
