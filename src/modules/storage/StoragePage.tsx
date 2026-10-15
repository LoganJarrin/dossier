import { useEffect, useMemo, useState } from "react";
import { HardDrive, RefreshCw, X } from "lucide-react";
import { PageHeader } from "@/components/dossier/PageHeader";
import { Button } from "@/components/ui/button";
import { errorMessage } from "@/lib/ipc";
import { useScanActions, useScanProgress, useStorageView, type Progress, type StorageView } from "./api";
import { defaultSelection } from "./cleanText";
import { Explorer } from "./Explorer";
import { formatCount, scannedAt } from "./format";
import { Guidance, StatStrip } from "./Overview";
import { Recommendations } from "./Recommendations";
import { formatBytes } from "@/lib/format";

function ScanControls({ view, progress }: { view: StorageView; progress: Progress | null }) {
  const { scan, cancel } = useScanActions();
  if (view.scanning) {
    return (
      <>
        <span className="hidden max-w-[360px] truncate font-mono text-[11.5px] text-muted-foreground tabular md:inline">
          {progress ? `${formatBytes(progress.bytes)} · ${formatCount(progress.files)} files · ${progress.current}` : "Starting…"}
        </span>
        <Button size="sm" variant="outline" onClick={() => cancel.mutate()} disabled={cancel.isPending}>
          <X /> Cancel
        </Button>
      </>
    );
  }
  return (
    <>
      {view.scan && (
        <span className="text-[12px] text-muted-foreground">Scanned {scannedAt(view.scan.finishedAt)}</span>
      )}
      <Button size="sm" variant="outline" onClick={() => scan.mutate()} disabled={scan.isPending}>
        <RefreshCw /> {view.scan ? "Rescan" : "Scan now"}
      </Button>
    </>
  );
}

function FirstScan({ view, progress }: { view: StorageView; progress: Progress | null }) {
  const { scan } = useScanActions();
  return (
    <div className="mx-auto mt-16 max-w-md rounded-lg border bg-card/60 p-6 text-center">
      <HardDrive className="mx-auto size-6 text-muted-foreground" />
      {view.scanning ? (
        <>
          <p className="mt-3 text-[14px] font-medium">Scanning your home folder…</p>
          <p className="mt-1 font-mono text-[12px] text-muted-foreground tabular">
            {progress ? `${formatBytes(progress.bytes)} · ${formatCount(progress.files)} files` : "Starting…"}
          </p>
          <p className="mt-1 truncate font-mono text-[11px] text-faint">{progress?.current}</p>
        </>
      ) : (
        <>
          <p className="mt-3 text-[14px] font-medium">Dossier has not scanned your disk yet.</p>
          <p className="mt-1 text-[12.5px] leading-5 text-muted-foreground">
            A scan reads your home folder at low priority and takes a few minutes. It leaves out Desktop, Documents, Downloads
            and other private folders, so macOS never asks for permission; you can include them in Settings under Storage.
          </p>
          <Button className="mt-4" size="sm" onClick={() => scan.mutate()} disabled={scan.isPending}>
            Scan now
          </Button>
          {scan.error && <p className="mt-2 text-[12px] text-failed">{errorMessage(scan.error)}</p>}
        </>
      )}
    </div>
  );
}

/** /storage: what fills the disk, what is safe to remove, and when to do it. */
export function StoragePage() {
  const q = useStorageView();
  const view = q.data;
  const progress = useScanProgress(view?.progress ?? null, view?.scanning ?? false);
  const recs = useMemo(() => view?.recommendations ?? [], [view]);
  const [selected, setSelected] = useState<Set<string> | null>(null);
  // Start with every runnable Safe item selected (Review items start
  // unticked); keep the owner's choice afterwards, dropping ids that
  // disappear after a cleanup or rescan.
  useEffect(() => {
    if (!view) return;
    setSelected((prev) => {
      const ids = new Set(recs.map((r) => r.id));
      if (prev === null) return defaultSelection(recs);
      return new Set([...prev].filter((id) => ids.has(id)));
    });
  }, [view, recs]);
  const chosen = selected ?? new Set<string>();
  const selectedBytes = recs.filter((r) => chosen.has(r.id)).reduce((a, r) => a + r.bytes, 0);
  const recPaths = useMemo(() => recs.flatMap((r) => r.paths), [recs]);

  return (
    <div className="flex h-full min-h-0 flex-col">
      <PageHeader
        title="Storage"
        description="What fills your disk, and what is safe to remove"
        actions={view && <ScanControls view={view} progress={progress} />}
      />
      {q.error && <p className="px-6 py-4 text-[13px] text-failed">{errorMessage(q.error)}</p>}
      {view && !view.tree && <FirstScan view={view} progress={progress} />}
      {view?.tree && (
        <div className="flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto p-4 lg:overflow-hidden">
          <StatStrip
            disk={view.disk}
            scan={view.scan}
            recs={recs}
            selectedBytes={selectedBytes}
            privateSkipped={view.privateFolders.length > 0}
          />
          <Guidance disk={view.disk} recs={recs} scan={view.scan} />
          <div className="grid min-h-0 flex-1 grid-cols-1 gap-3 lg:grid-cols-[minmax(0,1fr)_380px]">
            <Explorer tree={view.tree} recPaths={recPaths} privateFolders={view.privateFolders} />
            <div className="min-h-[420px] lg:min-h-0">
              <Recommendations
                recs={recs}
                home={view.home}
                selected={chosen}
                busy={view.scanning || view.cleaning}
                onSelect={setSelected}
              />
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
