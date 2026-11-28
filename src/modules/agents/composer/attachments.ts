/**
 * Composer attachments in the webview: files are read to base64 and sent
 * with the message; Rust checks names, sizes and image bytes again and
 * writes them into the thread's worktree. The limits mirror
 * src-tauri/src/modules/agents/composer/attachments.rs.
 */

export const IMAGE_TYPES = ["image/png", "image/jpeg", "image/gif", "image/webp"];
export const MAX_ATTACHMENTS = 10;
export const MAX_IMAGE_BYTES = 5 * 1024 * 1024;
export const MAX_FILE_BYTES = 20 * 1024 * 1024;
/** A text paste this big or bigger becomes a text-file attachment. */
export const LARGE_PASTE_BYTES = 32 * 1024;

export interface Attachment {
  id: string;
  name: string;
  /** MIME type as the browser reported it ("" when unknown). */
  type: string;
  size: number;
  /** Base64 of the bytes. */
  data: string;
}

export const isImage = (a: { type: string }) => IMAGE_TYPES.includes(a.type);

export const byteLength = (text: string) => new TextEncoder().encode(text).length;

export const isLargePaste = (text: string) => byteLength(text) >= LARGE_PASTE_BYTES;

/** Why a file can't be attached, or null when it can. */
export function refusal(file: { name: string; type: string; size: number }): string | null {
  if (file.size === 0) return `${file.name} is empty`;
  if (isImage(file) && file.size > MAX_IMAGE_BYTES) return `${file.name} is over the 5 MB limit for images`;
  if (file.size > MAX_FILE_BYTES) return `${file.name} is over the 20 MB limit for files`;
  return null;
}

export function formatSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${Math.round(bytes / 1024)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

function toBase64(bytes: Uint8Array): string {
  let s = "";
  for (let i = 0; i < bytes.length; i += 0x8000) s += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(s);
}

const newId = () => (typeof crypto !== "undefined" && "randomUUID" in crypto ? crypto.randomUUID() : `${Date.now()}-${Math.random()}`);

export async function readFile(file: File): Promise<Attachment> {
  const bytes = new Uint8Array(await file.arrayBuffer());
  // A pasted screenshot has no name; give it one Rust accepts.
  const name = file.name || (isImage(file) ? `pasted-image.${file.type.split("/")[1] ?? "png"}` : "pasted-file");
  return { id: newId(), name, type: file.type, size: bytes.length, data: toBase64(bytes) };
}

/** A big text paste as a `.txt` attachment. */
export function textAttachment(text: string, n: number): Attachment {
  const bytes = new TextEncoder().encode(text);
  return { id: newId(), name: n > 1 ? `pasted-text-${n}.txt` : "pasted-text.txt", type: "text/plain", size: bytes.length, data: toBase64(bytes) };
}

/** What `agents_composer_send` and `agents_thread_start` take. */
export const payload = (list: readonly Attachment[]) => list.map(({ name, data }) => ({ name, data }));

/** The prompt to send when only attachments were given (Rust needs some text). */
export const ATTACHMENTS_ONLY_PROMPT = "See the attached files.";
