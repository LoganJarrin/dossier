import { useEffect, useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import { errorMessage } from "@/lib/ipc";
import { commands, events } from "@/lib/bindings";
import type { Category, Tier, Action, Disk, Progress, ScanInfo, ItemState } from "@/lib/bindings";
export type { Category, Tier, Action, Disk, Progress, ScanInfo, ItemState };
import type { TreeNode_Serialize, Recommendation_Serialize, StorageView_Serialize, StorageSummary_Serialize, ItemReport_Serialize, CleanRun_Serialize, ChromeCleanupStatus_Serialize, ChromeCleanupRun } from "@/lib/bindings";
export type { ChromeCleanupRun };
export type TreeNode = TreeNode_Serialize;
export type Recommendation = Recommendation_Serialize;
export type StorageView = StorageView_Serialize;
export type StorageSummary = StorageSummary_Serialize;
export type ItemReport = ItemReport_Serialize;
export type CleanRun = CleanRun_Serialize;
export type ChromeCleanupStatus = ChromeCleanupStatus_Serialize;

export const keys = {
  all: ["storage"] as const,
  view: ["storage", "view"] as const,
  summary: ["storage", "summary"] as const,
  chrome: ["storage", "chrome"] as const,
};

export const storageApi = {
  view: () => commands.storageView(),
  summary: () => commands.storageSummary(),
  scan: () => commands.storageScan(),
  cancel: () => commands.storageCancel(),
  script: (ids: string[]) => commands.storageScript(ids),
  cleanMany: (ids: string[], includeReview: boolean) => commands.storageCleanMany(ids, includeReview),
  reveal: (path: string) => commands.storageReveal(path),
  openFullDiskAccess: () => commands.storageOpenFullDiskAccess(),
  chromeStatus: () => commands.storageChromeStatus(),
  chromeCleanNow: () => commands.storageChromeCleanNow(),
};

/** Refresh every storage query when a scan ends; the page reports failures. */
function useStorageEvents(report: boolean) {
  const qc = useQueryClient();
  useEffect(() => {
    const off = events.storageUpdated.listen(({ payload: d }) => {
      void qc.invalidateQueries({ queryKey: keys.all });
      if (report && d.error) toast.error(d.error);
    });
    return () => {
      void off.then((f) => f());
    };
  }, [qc, report]);
}

export function useStorageView() {
  useStorageEvents(true);
  return useQuery({ queryKey: keys.view, queryFn: storageApi.view, refetchInterval: 5 * 60_000 });
}

export function useStorageSummary() {
  useStorageEvents(false);
  return useQuery({ queryKey: keys.summary, queryFn: storageApi.summary, refetchInterval: 5 * 60_000 });
}

/** Live progress while a scan runs; starts from the view's last known value. */
export function useScanProgress(initial: Progress | null, scanning: boolean): Progress | null {
  const [progress, setProgress] = useState<Progress | null>(initial);
  useEffect(() => {
    if (!scanning) setProgress(null);
  }, [scanning]);
  useEffect(() => {
    const off = events.storageProgress.listen((e) => setProgress(e.payload));
    return () => {
      void off.then((f) => f());
    };
  }, []);
  return scanning ? (progress ?? initial) : null;
}

export function useScanActions() {
  const qc = useQueryClient();
  const refresh = () => void qc.invalidateQueries({ queryKey: keys.all });
  const scan = useMutation({
    mutationFn: storageApi.scan,
    onSuccess: refresh,
    onError: (e) => toast.error(errorMessage(e)),
  });
  const cancel = useMutation({ mutationFn: storageApi.cancel, onSuccess: refresh });
  return { scan, cancel };
}
