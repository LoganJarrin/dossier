import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import { errorMessage } from "@/lib/ipc";

/**
 * Hooks for a scheduled check with a status and a "Check now" (CI failures,
 * Dependabot): the status polls while a check runs, and Check now writes the
 * fresh status straight into the cache.
 */
export function watcherHooks<S extends { running: boolean }>(name: string, done: string, api: { status: () => Promise<S>; checkNow: () => Promise<S> }) {
  const all = ["agents", name] as const;
  const status = ["agents", name, "status"] as const;
  const useStatus = () =>
    useQuery({
      queryKey: status,
      queryFn: api.status,
      refetchInterval: (q) => (q.state.data?.running ? 5_000 : false),
    });
  function useCheckNow() {
    const qc = useQueryClient();
    return useMutation({
      mutationFn: api.checkNow,
      onSuccess: (s) => {
        qc.setQueryData(status, s);
        toast.success(done);
      },
      onError: (e) => toast.error(errorMessage(e)),
      onSettled: () => qc.invalidateQueries({ queryKey: all }),
    });
  }
  return { keys: { all, status }, useStatus, useCheckNow };
}

/** "Tue, Oct 20, 4:30 PM" in US 12-hour time. */
export function formatWhen(iso: string): string {
  return new Date(iso).toLocaleString("en-US", { weekday: "short", month: "short", day: "numeric", hour: "numeric", minute: "2-digit", hour12: true });
}
