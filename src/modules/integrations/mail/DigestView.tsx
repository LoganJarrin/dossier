import { cn } from "@/lib/utils";
import type { DigestLine, MailDigest } from "../api";
import { openMessage } from "./reader/openMessage";
import { targetFromLine } from "./reader/target";

const TONE: Record<string, string> = {
  action: "bg-needs",
  fyi: "bg-running",
  newsletter: "bg-faint",
};

export function DigestLineRow({ line, showAccount }: { line: DigestLine; showAccount: boolean }) {
  return (
    <li>
      <button
        onClick={() => openMessage(targetFromLine(line))}
        className="group flex w-full items-baseline gap-2 rounded-md px-2 py-1 text-left text-[13px] hover:bg-accent"
      >
        <span className="min-w-0 flex-1">{line.text}</span>
        {showAccount && <span className="shrink-0 font-mono text-[11px] text-faint">{line.account}</span>}
      </button>
    </li>
  );
}

/** Needs action / FYI / Newsletters, one line each; a line opens its email in Dossier's reader. */
export function DigestView({ digest, showAccount }: { digest: MailDigest; showAccount: boolean }) {
  return (
    <div className="space-y-4">
      {digest.aiError && (
        <p className="rounded-md border border-needs/40 bg-needs/10 px-3 py-2 text-[12.5px]">
          The AI summary could not be written, so messages are listed by sender and subject instead. {digest.aiError}
        </p>
      )}
      {digest.sections.map((s) => (
        <section key={s.key}>
          <h3 className="micro-label mb-1 flex items-center gap-2">
            <span className={cn("size-1.5 rounded-full", TONE[s.key])} />
            {s.title}
            <span className="tabular text-faint">{s.items.length}</span>
          </h3>
          {s.items.length === 0 ? (
            <p className="px-2 py-1 text-[12.5px] text-faint">Nothing here.</p>
          ) : (
            <ul>
              {s.items.map((l) => (
                <DigestLineRow key={`${l.account}:${l.threadId}`} line={l} showAccount={showAccount} />
              ))}
            </ul>
          )}
        </section>
      ))}
    </div>
  );
}
