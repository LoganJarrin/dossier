import { useQuery } from "@tanstack/react-query";
import { toast } from "sonner";
import { keys } from "../api";
import { moduleAction } from "@/lib/query";
import { commands } from "@/lib/bindings";
import type { GroupCount, FolderOption, MailConfig } from "@/lib/bindings";
export type { GroupCount, FolderOption, MailConfig };
import type { InboxRow_Serialize, MailInbox_Serialize } from "@/lib/bindings";
export type InboxRow = InboxRow_Serialize;
export type MailInbox = MailInbox_Serialize;

export type MailFolder = {
  id: string;
  name: string;
  builtin: boolean;
  /** Promotions: left out of "All" and tucked away in the rail. */
  hidden: boolean;
  /** Including the folders nested in it (Dev & services counts GitHub). */
  unread: number;
  /** GitHub repositories or Dev services, largest first. */
  groups: GroupCount[];
  /** The folder this one is nested in (GitHub → "dev"). */
  parent: string | null;
};
export type MailRule = { id: number; pattern: string; folder: string };

/** Rail names for rows without a sub-group (mirror inbox::NO_REPO / NO_SERVICE). */
export const GROUP_FALLBACK: Record<string, string> = { github: "Other activity", dev: "Other services" };

/** Folders the AI digest and the Home brief cover. */
export const DIGEST_FOLDERS = ["important", "school"];

// ---- queries ----

const inboxKey = [...keys.all, "mail-inbox"] as const;
const configKey = [...keys.all, "mail-config"] as const;

export const useInbox = () => useQuery({ queryKey: inboxKey, queryFn: () => commands.integrationsMailInbox() });

export const useMailConfig = () =>
  useQuery({ queryKey: configKey, queryFn: () => commands.integrationsMailConfig() });

// ---- mutations ----

const useMailAction = moduleAction(keys.all);

type Ids = { account: string; messageIds: string[] };

export const useRestoreMail = () => useMailAction((p: Ids) => commands.integrationsMailRestore(p.account, p.messageIds));

/** Hide rows in Dossier only, with an Undo toast. Gmail keeps them unread. */
export function useDismissMail() {
  const restore = useRestoreMail();
  return useMailAction((p: Ids) =>
    commands.integrationsMailDismiss(p.account, p.messageIds).then(() => {
      const n = p.messageIds.length;
      toast.success(n === 1 ? "Hidden in Dossier." : `${n} messages hidden in Dossier.`, {
        action: { label: "Undo", onClick: () => restore.mutate(p) },
      });
    }),
  );
}

export const useCreateFolder = () =>
  useMailAction((name: string) => commands.integrationsMailFolderCreate(name), "Folder created.");

export const useDeleteFolder = () =>
  useMailAction((id: string) => commands.integrationsMailFolderDelete(id), "Folder deleted.");

export const useSetRule = () =>
  useMailAction(
    (p: { pattern: string; folder: string }) => commands.integrationsMailRuleSet(p.pattern, p.folder),
    "Rule saved. Mail was re-filed.",
  );

export const useDeleteRule = () =>
  useMailAction((id: number) => commands.integrationsMailRuleDelete(id), "Rule removed.");

export const useSetSchoolDomains = () =>
  useMailAction(
    (domains: string[]) => commands.integrationsMailSchoolDomainsSet(domains),
    "School domains saved.",
  );
