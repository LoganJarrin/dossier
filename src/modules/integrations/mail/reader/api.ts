import { useQuery } from "@tanstack/react-query";
import { commands } from "@/lib/bindings";
import type { FullMessage_Serialize } from "@/lib/bindings";
export type FullMessage = FullMessage_Serialize;

// ---- types (mirror src-tauri/src/modules/integrations/google/gmail_message.rs) ----

export type MailAddress = { name: string; address: string };

/** Listed only; downloading happens in Gmail. */
export type MailAttachment = { filename: string; mimeType: string; size: number; attachmentId: string | null };

/**
 * Kept outside `keys.all` on purpose: every integrations update invalidates
 * that prefix, and a message body never changes, so it should not refetch.
 * Bodies live only in this in-memory cache and are dropped 10 minutes after
 * the reader stops showing them.
 */
const messageKey = (account: string, id: string) => ["mail-message", account, id] as const;

export const useMailMessage = (account: string, id: string) =>
  useQuery({
    queryKey: messageKey(account, id),
    queryFn: () => commands.integrationsMailMessage(account, id),
    staleTime: Infinity,
    gcTime: 10 * 60_000,
    retry: 1,
    enabled: id.length > 0,
  });

/**
 * The message id to open for a thread, for digest lines stored before they
 * carried one (the thread's newest synced message, else its first message).
 * Disabled when the id is already known.
 */
export const useResolvedMessageId = (account: string, threadId: string | null, known: string | null) =>
  useQuery({
    // Under the integrations root, so a mail sync refreshes it.
    queryKey: ["integrations", "mail-resolve", account, threadId] as const,
    queryFn: () => commands.integrationsMailResolve(account, threadId ?? ""),
    enabled: !known && !!threadId,
    staleTime: 5 * 60_000,
    retry: 1,
  });
