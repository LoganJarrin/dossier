import { cspFor } from "./format";

/**
 * Turn untrusted email HTML into the `srcdoc` of a sandboxed iframe.
 *
 * The iframe itself is the security boundary (sandbox without allow-scripts
 * or allow-same-origin, so the email runs nothing and cannot reach the app).
 * This adds defence in depth and the reading defaults: a CSP meta that
 * blocks every load except inline styles and data: images (remote images
 * only after "Load images"), `<base target="_blank">` so links ask for a new
 * window, which the main window's new-window handler opens in the browser,
 * and a white "paper" stylesheet, since email assumes a white page.
 *
 * DOMParser documents are inert: parsing loads no images and runs nothing.
 */

/** Elements that could load, navigate or override our head; dropped outright. */
const DROP = "script, meta, base, link, iframe, frame, frameset, object, embed, applet";

/** Body attributes kept (presentational only). */
const BODY_ATTRS = ["style", "bgcolor", "text", "link", "vlink", "alink", "background", "class", "dir", "lang"];

const PAPER = [
  "html{color-scheme:light;background:#fff}",
  "body{margin:0;padding:16px 20px;color:#1f1f1f;background:#fff;",
  'font:14px/1.5 -apple-system,BlinkMacSystemFont,"Helvetica Neue",Helvetica,Arial,sans-serif;overflow-wrap:break-word}',
  "img{max-width:100%}",
  "pre{white-space:pre-wrap}",
  "a{color:#0b57d0}",
].join("");

function escapeAttr(value: string): string {
  return value.replace(/&/g, "&amp;").replace(/"/g, "&quot;").replace(/</g, "&lt;");
}

const UNSAFE_HREF = /^\s*(?:javascript|vbscript|data|file):/i;

export function buildSrcDoc(html: string, allowRemote: boolean): string {
  const doc = new DOMParser().parseFromString(html, "text/html");
  doc.querySelectorAll(DROP).forEach((el) => el.remove());
  doc.querySelectorAll("a[href], area[href]").forEach((a) => {
    const href = a.getAttribute("href") ?? "";
    if (UNSAFE_HREF.test(href)) {
      a.removeAttribute("href");
      return;
    }
    a.setAttribute("target", "_blank");
    a.setAttribute("rel", "noopener noreferrer");
  });
  const bodyAttrs = BODY_ATTRS.map((name) => {
    const value = doc.body.getAttribute(name);
    return value === null ? "" : ` ${name}="${escapeAttr(value)}"`;
  }).join("");
  return [
    "<!doctype html><html><head>",
    '<meta charset="utf-8">',
    `<meta http-equiv="Content-Security-Policy" content="${cspFor(allowRemote)}">`,
    '<meta name="referrer" content="no-referrer">',
    '<base target="_blank">',
    `<style>${PAPER}</style>`,
    doc.head.innerHTML,
    `</head><body${bodyAttrs}>`,
    doc.body.innerHTML,
    "</body></html>",
  ].join("");
}
