import { useNavigate } from "react-router";
import { DatabaseBackup } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Widget } from "@/components/dossier/Widget";
import { errorMessage } from "@/lib/ipc";
import { backupApi, useBackupStatus, useStatusMutation } from "./api";
import { timeAgo } from "@/lib/format";

/** Home: shown only when the newest backup is over three days old. */
export function BackupWidget() {
  const q = useBackupStatus();
  const now = useStatusMutation((_: void) => backupApi.now());
  const navigate = useNavigate();
  const s = q.data;
  if (!s || !s.stale) return null;
  const failed = s.lastRun && !s.lastRun.ok ? s.lastRun.error : null;
  return (
    <Widget
      title="Backups"
      icon={DatabaseBackup}
      action={
        <Button size="xs" variant="ghost" onClick={() => navigate("/settings")}>
          Settings
        </Button>
      }
    >
      <p className="text-[12.5px] text-needs">
        {s.last ? `The last backup was ${timeAgo(s.last.createdAt)}.` : "Dossier has not been able to make a backup yet."}
      </p>
      {(now.error || failed) && (
        <p className="mt-1 text-[11.5px] text-muted-foreground">{now.error ? errorMessage(now.error) : failed}</p>
      )}
      <Button
        className="mt-2.5"
        size="sm"
        variant="outline"
        disabled={s.running || now.isPending}
        onClick={() => now.mutate()}
      >
        {s.running || now.isPending ? "Backing up…" : "Back up now"}
      </Button>
    </Widget>
  );
}
