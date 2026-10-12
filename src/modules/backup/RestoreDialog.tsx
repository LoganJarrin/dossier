import { useState } from "react";
import { useMutation } from "@tanstack/react-query";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle, DialogTrigger } from "@/components/ui/dialog";
import { errorMessage } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { backupApi, useBackupList } from "./api";
import { formatBytes } from "@/lib/format";

/** "Restore…": pick a backup, confirm, and Dossier relaunches into it. */
export function RestoreDialog({ disabled }: { disabled?: boolean }) {
  const [open, setOpen] = useState(false);
  const [picked, setPicked] = useState<string | null>(null);
  const list = useBackupList(open);
  const restore = useMutation({ mutationFn: (name: string) => backupApi.restore(name) });

  return (
    <Dialog
      open={open}
      onOpenChange={(v) => {
        // Stays open while a restore is being prepared; reopening starts clean.
        if (!v && restore.isPending) return;
        setOpen(v);
        if (!v) {
          setPicked(null);
          restore.reset();
        }
      }}
    >
      <DialogTrigger asChild>
        <Button size="sm" variant="outline" disabled={disabled}>
          Restore…
        </Button>
      </DialogTrigger>
      <DialogContent className="sm:max-w-md">
        <DialogHeader>
          <DialogTitle>Restore a backup</DialogTitle>
          <DialogDescription>
            Dossier will relaunch and replace everything with the backup you pick. Your current data is kept in the backups
            folder as a pre-restore copy, so this can be undone.
          </DialogDescription>
        </DialogHeader>
        <div className="max-h-64 overflow-y-auto rounded-md border">
          {list.isError && <p className="p-3 text-[12.5px] text-failed">{errorMessage(list.error)}</p>}
          {list.data?.length === 0 && <p className="p-3 text-[12.5px] text-muted-foreground">No backups yet.</p>}
          {list.data?.map((f) => (
            <button
              key={f.name}
              type="button"
              onClick={() => setPicked(f.name)}
              className={cn(
                "flex w-full items-center justify-between gap-3 border-b px-3 py-2 text-left text-[12.5px] last:border-b-0 hover:bg-accent/60",
                picked === f.name && "bg-accent",
              )}
            >
              <span className="font-mono tabular">{f.day}</span>
              <span className="text-muted-foreground tabular">
                {new Date(f.createdAt).toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" })} ·{" "}
                {formatBytes(f.bytes)}
              </span>
            </button>
          ))}
        </div>
        {restore.error && <p className="text-[11.5px] text-failed">{errorMessage(restore.error)}</p>}
        <DialogFooter>
          <Button
            size="sm"
            variant="destructive"
            disabled={!picked || restore.isPending}
            onClick={() => picked && restore.mutate(picked)}
          >
            {restore.isPending ? "Restoring…" : picked ? `Restore ${picked.slice(8, 18)} and relaunch` : "Pick a backup"}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
