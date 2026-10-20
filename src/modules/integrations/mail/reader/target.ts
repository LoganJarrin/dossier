// Pure helpers that turn the places Dossier shows an email (digest lines,
// Home brief lines, ⌘K results) into something the in-app reader can open.
// No imports, so `node --experimental-strip-types --test` can run the tests.

/**
 * One email to open in the reader. `id` is the Gmail message id; when only
 * the thread is known (digests stored before lines carried the message id),
 * the reader asks `integrations_mail_resolve` for it.
 */
export type MailTarget = {
  account: string;
  id: string | null;
  threadId: string | null;
  /** Shown while the message loads. */
  subject?: string;
  from?: string;
  /** Gmail link, used only by the labelled "Open in Gmail" fallback. */
  link?: string | null;
};

const ID = /^[A-Za-z0-9]{1,64}$/;

const validId = (v: string | null | undefined): string | null => (v && ID.test(v) ? v : null);

/** `https://mail.google.com/mail/u/<account>/#inbox/<thread>` → its parts. */
export function parseGmailThreadLink(link: string | null | undefined): { account: string; threadId: string } | null {
  const m = /^https:\/\/mail\.google\.com\/mail\/u\/([^/#?]+)\/#[a-z]+\/([A-Za-z0-9]+)$/.exec(link ?? "");
  if (!m) return null;
  let account: string;
  try {
    account = decodeURIComponent(m[1]);
  } catch {
    return null;
  }
  return account.includes("@") ? { account, threadId: m[2] } : null;
}

type LineLike = {
  text?: string;
  account?: string | null;
  threadId?: string | null;
  messageId?: string | null;
  link?: string | null;
};

/** A digest or Home brief line. Falls back to the Gmail link for account and thread. */
export function targetFromLine(line: LineLike): MailTarget | null {
  const parsed = parseGmailThreadLink(line.link);
  const account = line.account || parsed?.account || "";
  const threadId = validId(line.threadId) ?? validId(parsed?.threadId);
  const id = validId(line.messageId);
  if (!account.includes("@") || (!id && !threadId)) return null;
  return { account, id, threadId, subject: line.text, link: line.link ?? null };
}

type SearchLike = { kind: string; id: string; title: string; subtitle: string; href: string | null };

/** A ⌘K mail result, whose id is `<account>:<message id>`. */
export function targetFromSearchItem(it: SearchLike): MailTarget | null {
  if (it.kind !== "mail") return null;
  const at = it.id.lastIndexOf(":");
  if (at <= 0) return null;
  const account = it.id.slice(0, at);
  const id = validId(it.id.slice(at + 1));
  if (!account.includes("@") || !id) return null;
  return {
    account,
    id,
    threadId: parseGmailThreadLink(it.href)?.threadId ?? null,
    subject: it.title,
    from: it.subtitle,
    link: it.href,
  };
}

/** Stable identity for keying the reader, so it resets when another email opens. */
export const targetKey = (t: MailTarget): string => `${t.account}|${t.id ?? `thread:${t.threadId ?? ""}`}`;
