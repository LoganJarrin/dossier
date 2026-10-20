/** Pure helpers for the mail reader (no imports, so `node --test` can run them). */

/**
 * CSP for the email document. Nothing may load except inline styles and
 * data: images, plus https images and fonts once the owner chooses "Load
 * images" (remote images are how senders track opens).
 */
export function cspFor(allowRemote: boolean): string {
  const remote = allowRemote ? " https:" : "";
  return [
    "default-src 'none'",
    `img-src data:${remote}`,
    "style-src 'unsafe-inline'",
    `font-src data:${remote}`,
    "form-action 'none'",
  ].join("; ");
}

const REMOTE = /\b(?:src|srcset|background)\s*=\s*["']?\s*(?:https?:)?\/\/|url\(\s*["']?\s*(?:https?:)?\/\//i;

/** Does the HTML reference remote images (img src, srcset, backgrounds, CSS url())? */
export function hasRemoteContent(html: string): boolean {
  return REMOTE.test(html);
}

export type TextSegment = { text: string; href?: string };

const URL_RE = /\bhttps?:\/\/[^\s<>"'`]+/gi;
const TRAILING = ".,;:!?]}>*";

function count(s: string, ch: string): number {
  return s.split(ch).length - 1;
}

/** Drop sentence punctuation after a URL, keeping a ")" the URL opened. */
function trimUrl(url: string): string {
  let u = url;
  while (u.length > 0) {
    const last = u[u.length - 1];
    if (TRAILING.includes(last) || (last === ")" && count(u, "(") < count(u, ")"))) {
      u = u.slice(0, -1);
    } else {
      break;
    }
  }
  return u;
}

/** Split plain text into runs of text and http(s) links. */
export function splitLinks(text: string): TextSegment[] {
  const out: TextSegment[] = [];
  let last = 0;
  for (const m of text.matchAll(URL_RE)) {
    const start = m.index ?? 0;
    const url = trimUrl(m[0]);
    if (url.length <= "https://".length) continue;
    if (start > last) out.push({ text: text.slice(last, start) });
    out.push({ text: url, href: url });
    last = start + url.length;
  }
  if (last < text.length) out.push({ text: text.slice(last) });
  return out;
}

/** "Oct 19, 4:30 PM"; the year is added for mail from another year. */
export function fmtMailDate(iso: string, now = new Date()): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return "";
  return d.toLocaleString("en-US", {
    month: "short",
    day: "numeric",
    year: d.getFullYear() === now.getFullYear() ? undefined : "numeric",
    hour: "numeric",
    minute: "2-digit",
    hour12: true,
  });
}

/** "820 B", "48 KB", "2.4 MB". */
export function fmtBytes(n: number): string {
  if (!Number.isFinite(n) || n < 1024) return `${Math.max(0, Math.round(n || 0))} B`;
  if (n < 1024 * 1024) return `${Math.round(n / 1024)} KB`;
  return `${(n / (1024 * 1024)).toFixed(1)} MB`;
}
