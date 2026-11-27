import { useCallback, useState } from "react";
import { useQueries, useQuery, useQueryClient, type QueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import { errorMessage } from "@/lib/ipc";
import { api, type Item } from "../api";
import { fromPage, patchItem, prependPage, withLive, type Transcript } from "./cache";

export type RunTranscript = Transcript<Item>;

/** Items in the first page and in each "Load earlier". */
export const PAGE_SIZE = 200;

export const transcriptKeys = {
  items: (runId: number) => ["agents", "items", runId] as const,
  result: (runId: number, itemId: string) => ["agents", "itemResult", runId, itemId] as const,
};

/** Live items that arrived while a run's first page was being read, by run. */
const inFlight = new Map<number, Item[]>();

/**
 * Patch one live item into its run's cached transcript. A run nobody has
 * loaded is skipped (its first read gets the item from SQLite); a read in
 * flight keeps the item to lay over its result.
 */
export function applyLiveItem(qc: QueryClient, runId: number, item: Item) {
  inFlight.get(runId)?.push(item);
  const key = transcriptKeys.items(runId);
  if (!qc.getQueryData<RunTranscript>(key)) return;
  qc.setQueryData<RunTranscript>(key, (old) => (old ? patchItem(old, item) : old));
}

async function loadNewest(runId: number): Promise<RunTranscript> {
  const live: Item[] = [];
  inFlight.set(runId, live);
  try {
    const page = await api.itemsPage(runId, null, PAGE_SIZE);
    return withLive(fromPage(page.items, page.hasMore), live);
  } finally {
    if (inFlight.get(runId) === live) inFlight.delete(runId);
  }
}

/** A run's transcript (newest page, then live patches); off while `runId` is null. */
export function useTranscript(runId: number | null) {
  return useQuery({
    queryKey: transcriptKeys.items(runId ?? -1),
    queryFn: () => loadNewest(runId as number),
    enabled: runId !== null,
    staleTime: Infinity,
  });
}

const dataOf = (results: readonly { data?: RunTranscript }[]) => results.map((r) => r.data);

/** The runs' transcripts as far as they are cached (undefined for a run never opened); never fetches. */
export function useLoadedTranscripts(runIds: readonly number[]): (RunTranscript | undefined)[] {
  return useQueries({
    queries: runIds.map((id) => ({ queryKey: transcriptKeys.items(id), queryFn: () => loadNewest(id), enabled: false, staleTime: Infinity })),
    combine: dataOf,
  });
}

/** "Load earlier": fetch the page before the oldest loaded item and put it in front; resolves true when rows were added. */
export function useLoadEarlier(runId: number) {
  const qc = useQueryClient();
  const [loading, setLoading] = useState(false);
  const load = useCallback(async () => {
    const key = transcriptKeys.items(runId);
    const before = qc.getQueryData<RunTranscript>(key)?.oldestOrdinal ?? null;
    if (before === null || loading) return false;
    setLoading(true);
    try {
      const page = await api.itemsPage(runId, before, PAGE_SIZE);
      const next = qc.setQueryData<RunTranscript>(key, (old) => (old ? prependPage(old, before, page.items, page.hasMore) : old));
      return (next?.oldestOrdinal ?? before) !== before;
    } catch (e) {
      toast.error(errorMessage(e));
      return false;
    } finally {
      setLoading(false);
    }
  }, [qc, runId, loading]);
  return { load, loading };
}

/** A tool item's full stored output, fetched once it is asked for. */
export function useItemResult(runId: number, itemId: string, enabled: boolean) {
  return useQuery({
    queryKey: transcriptKeys.result(runId, itemId),
    queryFn: () => api.itemResult(runId, itemId),
    enabled,
    staleTime: Infinity,
  });
}
