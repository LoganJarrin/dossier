import { useEffect } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { commands, events } from "@/lib/bindings";
import type { LastPush, ConnectorStatus } from "@/lib/bindings";
export type { LastPush, ConnectorStatus };

const KEY = ["connector", "status"] as const;

export const connectorApi = {
  status: () => commands.connectorStatus(),
  set: (enabled: boolean, endpoint: string) => commands.connectorSet(enabled, endpoint),
  generateSecret: () => commands.connectorGenerateSecret(),
  revealSecret: () => commands.connectorSecretReveal(),
  pushNow: () => commands.connectorPushNow(),
};

/** Status, refreshed after every push and once a minute. */
export function useConnectorStatus() {
  const qc = useQueryClient();
  useEffect(() => {
    const unlisten = events.connectorStatus.listen(() => {
      void qc.invalidateQueries({ queryKey: KEY });
    });
    return () => {
      void unlisten.then((f) => f());
    };
  }, [qc]);
  return useQuery({ queryKey: KEY, queryFn: connectorApi.status, refetchInterval: 60_000 });
}

/** Mutations that return a fresh status write it straight into the cache. */
export function useStatusMutation<A>(fn: (a: A) => Promise<ConnectorStatus>) {
  const qc = useQueryClient();
  return useMutation({ mutationFn: fn, onSuccess: (next) => qc.setQueryData(KEY, next) });
}

export function useGenerateSecret() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: connectorApi.generateSecret,
    onSuccess: () => void qc.invalidateQueries({ queryKey: KEY }),
  });
}

/** "Oct 22 at 4:30 PM". */
export function when(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return "";
  const day = d.toLocaleDateString("en-US", { month: "short", day: "numeric" });
  const time = d.toLocaleTimeString("en-US", { hour: "numeric", minute: "2-digit", hour12: true });
  return `${day} at ${time}`;
}
