import { useMutation, useQueryClient, type QueryKey } from "@tanstack/react-query";
import { toast } from "sonner";
import { errorMessage } from "./ipc";

type ActionOptions = {
  /** Errors that are not failures worth a toast (a sign-in the user cancelled). */
  quiet?: (e: unknown) => boolean;
};

/**
 * A module's mutation hook: toasts failures, optionally toasts success, and
 * refreshes everything under `key` when it settles. `key` is also the
 * mutation key, so listeners (the Home brief) can tell which module wrote.
 */
export function moduleAction(key: QueryKey, opts: ActionOptions = {}) {
  return function useModuleAction<A, R>(fn: (args: A) => Promise<R>, success?: string) {
    const qc = useQueryClient();
    return useMutation({
      mutationKey: key,
      mutationFn: fn,
      onSuccess: () => {
        if (success) toast.success(success);
      },
      onError: (e) => {
        if (!opts.quiet?.(e)) toast.error(errorMessage(e));
      },
      onSettled: () => qc.invalidateQueries({ queryKey: key }),
    });
  };
}
