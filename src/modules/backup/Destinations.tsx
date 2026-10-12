import { open as pickFolder } from "@tauri-apps/plugin-dialog";
import { Button } from "@/components/ui/button";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { errorMessage } from "@/lib/ipc";
import { usePatchBackupSettings, useDriveCheck, type BackupStatus } from "./api";

const NONE = "__none__";

function Hint({ children }: { children: React.ReactNode }) {
  return <span className="mt-0.5 block text-[11.5px] text-muted-foreground">{children}</span>;
}

/** "Also copy to folder…": a second copy anywhere the Mac can write. */
export function FolderDestination({ status }: { status: BackupStatus }) {
  const save = usePatchBackupSettings();
  const folder = status.settings.folder;
  const choose = async () => {
    const picked = await pickFolder({ directory: true, multiple: false, title: "Also copy backups to…" });
    if (typeof picked === "string") save.mutate({ folder: picked });
  };
  return (
    <div className="text-[12.5px]">
      <span className="block text-foreground">Second copy in a folder</span>
      <Hint>
        A backup on the same disk does not survive the disk. If you pick the Google Drive for desktop folder
        (~/Library/CloudStorage/GoogleDrive-…/My Drive) or an external drive, every daily backup is also copied there, which
        gives you a copy off this Mac. The same 14 daily and 8 weekly backups are kept in that folder.
      </Hint>
      <div className="mt-2 flex items-center gap-2">
        {folder ? (
          <span className="min-w-0 flex-1 truncate font-mono text-[12px]" title={folder}>
            {folder}
          </span>
        ) : (
          <span className="flex-1 text-muted-foreground">No folder chosen</span>
        )}
        <Button size="sm" variant="outline" disabled={save.isPending} onClick={() => void choose()}>
          {folder ? "Change…" : "Also copy to folder…"}
        </Button>
        {folder && (
          <Button
            size="sm"
            variant="ghost"
            disabled={save.isPending}
            onClick={() => save.mutate({ folder: null })}
          >
            Stop
          </Button>
        )}
      </div>
      {save.error && <p className="mt-1 text-[11.5px] text-failed">{errorMessage(save.error)}</p>}
      {status.lastRun?.folderError && (
        <p className="mt-1 text-[11.5px] text-failed">Last copy failed: {status.lastRun.folderError}</p>
      )}
    </div>
  );
}

/** "Upload to Google Drive": a connected account's Drive, folder "Dossier Backups". */
export function DriveDestination({ status }: { status: BackupStatus }) {
  const save = usePatchBackupSettings();
  const account = status.settings.driveAccount;
  const check = useDriveCheck(account);
  if (status.accounts.length === 0 && !account) {
    return (
      <div className="text-[12.5px]">
        <span className="block text-foreground">Upload to Google Drive</span>
        <Hint>Connect a Google account under Connected accounts to upload backups to its Drive.</Hint>
      </div>
    );
  }
  return (
    <div className="text-[12.5px]">
      <span className="block text-foreground">Upload to Google Drive</span>
      <Hint>
        Each backup is also uploaded to a folder named “Dossier Backups” in this account’s Drive, and older ones there are
        pruned the same way. Dossier can only see the files it created.
      </Hint>
      <div className="mt-2 flex items-center gap-2">
        <Select
          value={account ?? NONE}
          disabled={save.isPending}
          onValueChange={(v) => save.mutate({ driveAccount: v === NONE ? null : v })}
        >
          <SelectTrigger size="sm" className="w-72">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value={NONE}>Off</SelectItem>
            {status.accounts.map((email) => (
              <SelectItem key={email} value={email}>
                {email}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
        {account && check.data?.ok && <span className="text-[11.5px] text-done">Drive access granted</span>}
      </div>
      {account && check.data && !check.data.ok && (
        <p className="mt-1 text-[11.5px] text-needs">{check.data.message}</p>
      )}
      {save.error && <p className="mt-1 text-[11.5px] text-failed">{errorMessage(save.error)}</p>}
      {status.lastRun?.driveError && (
        <p className="mt-1 text-[11.5px] text-failed">Last upload failed: {status.lastRun.driveError}</p>
      )}
    </div>
  );
}
