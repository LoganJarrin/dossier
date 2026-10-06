import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { commands, type Value } from "./bindings";

/** Read a JSON setting from the core settings table, with a fallback. */
export function useSetting<T>(key: string, fallback: T) {
  return useSettingState(key, fallback).value;
}

/**
 * A setting plus whether it has loaded. `ready` is false while loading or
 * after a failed read, when `value` is only the fallback: controls that write
 * a value built from the current one (a map, a list) must wait for `ready`,
 * or one click would replace the stored value with the fallback.
 */
export function useSettingState<T>(key: string, fallback: T) {
  const q = useQuery({
    queryKey: ["settings", key],
    // A setting holds whatever JSON its owner wrote; T is that owner's shape.
    queryFn: async () => ((await commands.settingsGet(key)) as T | null) ?? fallback,
  });
  return { value: q.data ?? fallback, ready: q.isSuccess };
}

/**
 * Write a setting. The cache takes the new value at once, so a second change
 * made before the first finishes builds on it instead of on the old value;
 * a failed write puts the old value back.
 */
export function useSetSetting<T>(key: string) {
  const qc = useQueryClient();
  const queryKey = ["settings", key];
  return useMutation({
    mutationKey: queryKey,
    mutationFn: (value: T) => commands.settingsSet(key, value as Value),
    onMutate: async (value: T) => {
      await qc.cancelQueries({ queryKey });
      const previous = qc.getQueryData<T>(queryKey);
      qc.setQueryData<T>(queryKey, value);
      return { previous };
    },
    onError: (_e, _v, ctx) => {
      if (ctx) qc.setQueryData<T | undefined>(queryKey, ctx.previous);
    },
    onSettled: () => qc.invalidateQueries({ queryKey }),
  });
}
