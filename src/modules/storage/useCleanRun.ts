import { useEffect, useState, useRef } from "react";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import { errorMessage } from "@/lib/ipc";
import { events } from "@/lib/bindings";
import { keys, storageApi, type CleanRun, type ItemReport } from "./api";
import { resultSentence } from "./cleanText";
import { formatBytes } from "@/lib/format";

interface RunArgs {
  ids: string[];
  includeReview: boolean;
}

/**
 * One cleanup run: live per-item reports from `storage://clean-progress`,
 * the final result, a toast, and a refresh of every storage query.
 */
export function useCleanRun() {
  const qc = useQueryClient();
  const [reports, setReports] = useState<Record<string, ItemReport>>({});
  const [result, setResult] = useState<CleanRun | null>(null);
  // Progress only counts while this dialog's run is going.
  const active = useRef(false);
  useEffect(() => {
    const off = events.storageCleanProgress.listen(({ payload: r }) => {
      if (active.current) setReports((prev) => ({ ...prev, [r.id]: r }));
    });
    return () => {
      void off.then((f) => f());
    };
  }, []);
  const run = useMutation({
    mutationFn: ({ ids, includeReview }: RunArgs) => storageApi.cleanMany(ids, includeReview),
    onMutate: () => {
      active.current = true;
      setReports({});
      setResult(null);
    },
    onSuccess: (res) => {
      setResult(res);
      setReports(Object.fromEntries(res.items.map((i) => [i.id, i])));
      const s = resultSentence(res, formatBytes);
      toast.success(s.title, s.detail ? { description: s.detail } : undefined);
    },
    onError: (e) => toast.error(errorMessage(e)),
    onSettled: () => {
      active.current = false;
      void qc.invalidateQueries({ queryKey: keys.all });
    },
  });
  const reset = () => {
    setReports({});
    setResult(null);
    run.reset();
  };
  return { run, reports, result, reset };
}
