import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import { errorMessage } from "@/lib/ipc";
import { commands } from "@/lib/bindings";
import type { SecretsHealth } from "@/lib/bindings";
export type { SecretsHealth };

/**
 * Whether a secret is saved. No automatic retries: a failure here usually means
 * the keychain refused this build of Dossier, and retrying would only re-prompt.
 * Callers must show `error` instead of treating it as "not saved".
 */
export const useSecretExists = (name: string) =>
  useQuery({ queryKey: ["secret", name], queryFn: () => commands.secretExists(name), retry: false });

/** Set/get/delete round trip on a throwaway keychain entry. */
export const useSecretsHealth = () =>
  useQuery({
    queryKey: ["secrets", "health"] as const,
    queryFn: () => commands.secretsHealth(),
    retry: false,
    staleTime: 60_000,
  });

export function useSecretMutations(name: string) {
  const qc = useQueryClient();
  const refresh = () => {
    qc.invalidateQueries({ queryKey: ["secret", name] });
    qc.invalidateQueries({ queryKey: ["secrets", "health"] });
  };
  const save = useMutation({
    mutationFn: (value: string) => commands.secretSet(name, value),
    onSuccess: refresh,
    onError: (e) => toast.error(errorMessage(e)),
  });
  const remove = useMutation({
    mutationFn: () => commands.secretDelete(name),
    onSuccess: refresh,
    onError: (e) => toast.error(errorMessage(e)),
  });
  return { save, remove };
}
