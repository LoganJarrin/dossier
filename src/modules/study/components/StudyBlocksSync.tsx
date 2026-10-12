import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { AlertTriangle, RefreshCw } from "lucide-react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { errorMessage } from "@/lib/ipc";
import { api, useGcalStatus, useStudyGoogleAccounts } from "../api";

const OFF = "__off__";

function syncedLine(iso: string | null, count: number, name: string): string {
  if (!iso) return `Nothing written to “${name}” yet.`;
  const d = new Date(iso);
  const at = d.toLocaleString(undefined, { month: "short", day: "numeric", hour: "numeric", minute: "2-digit" });
  return `Last synced ${at} · ${count} ${count === 1 ? "block" : "blocks"} on “${name}”`;
}

/** Settings → Study: put study blocks on a Dossier-owned Google calendar (opt-in). */
export function StudyBlocksSync() {
  const qc = useQueryClient();
  const accounts = useStudyGoogleAccounts().data ?? [];
  const status = useGcalStatus().data;
  const [busy, setBusy] = useState(false);
  const current = status?.account ?? OFF;

  const run = async (fn: () => Promise<unknown>, done?: string) => {
    setBusy(true);
    try {
      await fn();
      if (done) toast.success(done);
    } catch (e) {
      toast.error(errorMessage(e));
    } finally {
      setBusy(false);
      await qc.invalidateQueries({ queryKey: ["study", "gcal"] });
    }
  };

  if (accounts.length === 0) {
    return (
      <p className="text-[12px] leading-relaxed text-muted-foreground">
        Connect a personal Google account under Connected accounts on this page to put study blocks on its calendar.
      </p>
    );
  }

  const chosen = accounts.find((a) => a.email === status?.account);
  const needsReconnect = !!status && status.account !== null && !status.canWrite;

  return (
    <div className="space-y-1.5">
      <div className="flex items-center gap-2">
        <Select
          value={current}
          disabled={busy}
          onValueChange={(v) => {
            if (v === current) return;
            void run(() => api.gcalSet(v === OFF ? null : v), v === OFF ? "Study blocks are no longer synced." : undefined);
          }}
        >
          <SelectTrigger size="sm" aria-label="Google account for study blocks" className="h-7 min-w-[240px] text-[12.5px]">
            <SelectValue placeholder="Off" />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value={OFF} className="text-[12.5px]">
              Off
            </SelectItem>
            {accounts.map((a) => (
              <SelectItem key={a.email} value={a.email} className="text-[12.5px]">
                {a.email}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
        {status?.account && !needsReconnect && (
          <Button size="xs" variant="outline" disabled={busy} onClick={() => void run(() => api.gcalSync(), "Study blocks synced.")}>
            <RefreshCw /> Sync now
          </Button>
        )}
      </div>
      {needsReconnect && (
        <p className="flex items-start gap-1.5 text-[12px] text-needs">
          <AlertTriangle className="mt-0.5 size-3.5 shrink-0" />
          <span>
            {chosen ? chosen.email : status?.account} was connected before Dossier could write to its own calendar. Reconnect
            it under Connected accounts to allow writing study blocks.
          </span>
        </p>
      )}
      {status?.account && !needsReconnect && (
        <span className="block text-[12px] text-muted-foreground">
          {syncedLine(status.lastSync, status.eventCount, status.calendarName)}
        </span>
      )}
      {status?.account && status.lastError && !needsReconnect && (
        <p className="flex items-start gap-1.5 text-[12px] text-failed">
          <AlertTriangle className="mt-0.5 size-3.5 shrink-0" />
          <span>{status.lastError}</span>
        </p>
      )}
    </div>
  );
}
