import { create } from "zustand";
import type { MailTarget } from "./target";

type MessageSheetState = { target: MailTarget | null };

/**
 * Which email the app-wide reader sheet shows (see `MessageSheet`, mounted
 * once by the shell through the integrations module's `Overlay`).
 */
export const useMessageSheet = create<MessageSheetState>(() => ({ target: null }));

/**
 * Open an email in Dossier's reader on top of the current page. Every place
 * that shows an email (digest, Home widget, Daily Brief, ⌘K) calls this
 * instead of opening Gmail in the browser.
 */
export function openMessage(target: MailTarget | null) {
  if (target) useMessageSheet.setState({ target });
}

export function closeMessage() {
  useMessageSheet.setState({ target: null });
}
