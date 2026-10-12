import { useMutation } from "@tanstack/react-query";
import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import { errorMessage } from "@/lib/ipc";
import { backupApi, useBackupStatus, usePatchBackupSettings, useStatusMutation } from "./api";
import { DriveDestination, FolderDestination } from "./Destinations";
import { RestoreDialog } from "./RestoreDialog";
import { formatBytes, timeAgo } from "@/lib/format";

/** Settings → "Backups". */
export function BackupSettings() {
  const q = useBackupStatus();
  const now = useStatusMutation((_: void) => backupApi.now());
  const setCfg = usePatchBackupSettings();
  const reveal = useMutation({ mutationFn: () => backupApi.reveal() });
  const cancel = useMutation({ mutationFn: backupApi.restoreCancel, onSuccess: () => void q.refetch() });

  if (q.isError) return <p className="text-[12.5px] text-failed">{errorMessage(q.error)}</p>;
  if (!q.data) return null;
  const s = q.data;
  const busy = s.running || now.isPending;
  const failed = s.lastRun && !s.lastRun.ok ? s.lastRun.error : null;

  return (
    <div className="space-y-5 text-[12.5px]">
      <p className="text-muted-foreground">
        Once a day Dossier saves a consistent copy of its database to the backups folder on this Mac and keeps the newest 14
        daily and 8 weekly copies. Passwords and sign-ins stay in the macOS keychain and are never part of a backup.
      </p>

      <div className="flex flex-wrap items-center gap-x-6 gap-y-2">
        <div>
          <span className="micro-label block">Last backup</span>
          <span className="tabular text-foreground">
            {s.last ? `${timeAgo(s.last.createdAt)} · ${formatBytes(s.last.bytes)}` : "None yet"}
          </span>
        </div>
        <div>
          <span className="micro-label block">Kept</span>
          <span className="tabular text-foreground">
            {s.count} · {formatBytes(s.totalBytes)}
          </span>
        </div>
        <div className="ml-auto flex items-center gap-2">
          <Button size="sm" variant="outline" disabled={busy} onClick={() => now.mutate()}>
            {busy ? "Backing up…" : "Back up now"}
          </Button>
          <Button size="sm" variant="outline" onClick={() => reveal.mutate()}>
            Reveal in Finder
          </Button>
          <RestoreDialog disabled={busy || s.count === 0} />
        </div>
      </div>

      {(now.error || reveal.error || failed) && (
        <p className="text-[11.5px] text-failed">
          {now.error ? errorMessage(now.error) : reveal.error ? errorMessage(reveal.error) : `Last backup failed: ${failed}`}
        </p>
      )}
      {s.pendingRestore && (
        <p className="text-[11.5px] text-needs">
          {s.pendingRestore} will be restored the next time Dossier starts.{" "}
          <button className="underline" onClick={() => cancel.mutate()}>
            Cancel
          </button>
        </p>
      )}

      <label className="flex items-start justify-between gap-6">
        <span>
          <span className="block text-foreground">Daily backups</span>
          <span className="mt-0.5 block text-[11.5px] text-muted-foreground">
            Runs shortly after launch when the last backup is a day old, then checks every half hour while Dossier is open.
          </span>
        </span>
        <Switch
          checked={s.settings.enabled}
          disabled={setCfg.isPending}
          onCheckedChange={(v) => setCfg.mutate({ enabled: v })}
        />
      </label>
      {setCfg.error && <p className="text-[11.5px] text-failed">{errorMessage(setCfg.error)}</p>}

      <FolderDestination status={s} />
      <DriveDestination status={s} />
    </div>
  );
}
