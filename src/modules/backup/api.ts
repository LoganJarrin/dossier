import { useEffect } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { commands, events } from "@/lib/bindings";
import type { BackupFile } from "@/lib/bindings";
export type { BackupFile };
import type { BackupSettings_Serialize, LastRun_Serialize, BackupStatus_Serialize, DriveCheck_Serialize } from "@/lib/bindings";
export type BackupSettings = BackupSettings_Serialize;
export type LastRun = LastRun_Serialize;
export type BackupStatus = BackupStatus_Serialize;
export type DriveCheck = DriveCheck_Serialize;

const keys = {
  status: ["backup", "status"] as const,
  list: ["backup", "list"] as const,
  drive: (email: string) => ["backup", "drive", email] as const,
};

/** The backend's patch reads "" as "none" for the folder and the Drive account. */
const orBlank = (v: string | null | undefined) => (v === null ? "" : v);

export const backupApi = {
  status: () => commands.backupStatus(),
  list: () => commands.backupList(),
  now: () => commands.backupNow(),
  patchSettings: (patch: Partial<BackupSettings>) =>
    commands.backupSettingsPatch({ enabled: patch.enabled, folder: orBlank(patch.folder), driveAccount: orBlank(patch.driveAccount) }),
  driveCheck: (email: string) => commands.backupDriveCheck(email),
  reveal: (name?: string) => commands.backupReveal(name ?? null),
  restore: (name: string) => commands.backupRestore(name),
  restoreCancel: () => commands.backupRestoreCancel(),
};

/** Status, refreshed on `backup://updated` and every few minutes. */
export function useBackupStatus() {
  const qc = useQueryClient();
  useEffect(() => {
    const unlisten = events.backupUpdated.listen(() => {
      void qc.invalidateQueries({ queryKey: ["backup"] });
    });
    return () => {
      void unlisten.then((f) => f());
    };
  }, [qc]);
  return useQuery({ queryKey: keys.status, queryFn: backupApi.status, refetchInterval: 5 * 60_000 });
}

export const useBackupList = (enabled: boolean) =>
  useQuery({ queryKey: keys.list, queryFn: backupApi.list, enabled });

export const useDriveCheck = (email: string | null) =>
  useQuery({
    queryKey: keys.drive(email ?? ""),
    queryFn: () => backupApi.driveCheck(email ?? ""),
    enabled: !!email,
    staleTime: 5 * 60_000,
  });

/** Mutations that return a fresh status write it straight into the cache. */
export function useStatusMutation<A>(fn: (a: A) => Promise<BackupStatus>) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: fn,
    onSuccess: (next) => {
      qc.setQueryData(keys.status, next);
      void qc.invalidateQueries({ queryKey: keys.list });
    },
  });
}

/**
 * Change some backup settings. Only the fields given are sent, and the
 * backend lays them over what is saved at that moment, so two quick changes
 * (a folder, then the Drive account) never undo each other.
 */
export function usePatchBackupSettings() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (patch: Partial<BackupSettings>) => backupApi.patchSettings(patch),
    onSuccess: (settings) => {
      qc.setQueryData<BackupStatus>(keys.status, (status) => status && { ...status, settings });
      void qc.invalidateQueries({ queryKey: keys.list });
    },
  });
}

