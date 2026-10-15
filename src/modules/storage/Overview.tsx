import type { ReactNode } from "react";
import { stripes } from "@/modules/home/snapshot/parts";
import { cn } from "@/lib/utils";
import type { Disk, Recommendation, ScanInfo } from "./api";
import { diskSentence, isLow } from "./format";
import { formatBytes } from "@/lib/format";

function Stat({ label, dot, value, note, className }: { label: string; dot?: string; value: string; note?: ReactNode; className?: string }) {
  return (
    <div className={cn("min-w-0 bg-card px-4 py-3", className)}>
      <p className="flex items-center gap-1.5 text-[12.5px] text-muted-foreground">
        {dot && <span className={cn("size-1.5 rounded-full", dot)} />}
        {label}
      </p>
      <p className="mt-1.5 flex flex-wrap items-baseline gap-x-2">
        <span className="font-mono text-[22px] leading-none font-medium tabular">{value}</span>
        {note && <span className="font-mono text-[11.5px] text-muted-foreground tabular">{note}</span>}
      </p>
    </div>
  );
}

const items = (n: number) => `${n} ${n === 1 ? "item" : "items"}`;

/** Four stat cards and a thin used / free disk bar. */
export function StatStrip({
  disk,
  scan,
  recs,
  selectedBytes,
  privateSkipped,
}: {
  disk: Disk | null;
  scan: ScanInfo | null;
  recs: Recommendation[];
  selectedBytes: number;
  /** Private folders were left out of the scan, so they count as not scanned. */
  privateSkipped: boolean;
}) {
  const safe = recs.filter((r) => r.tier === "safe");
  const review = recs.filter((r) => r.tier === "review");
  const sum = (v: Recommendation[]) => v.reduce((a, r) => a + r.bytes, 0);
  const notScanned = disk && scan ? Math.max(0, disk.used - scan.bytes) : null;
  const usedPct = disk ? (disk.used / Math.max(1, disk.total)) * 100 : 0;
  return (
    <section className="overflow-hidden rounded-lg border bg-card">
      <div className="grid grid-cols-2 gap-px bg-hairline lg:grid-cols-4">
        <Stat
          label="Free after cleanup"
          value={disk ? formatBytes(disk.free + selectedBytes) : "—"}
          note={selectedBytes > 0 ? <span className="text-done">+{formatBytes(selectedBytes)}</span> : undefined}
        />
        <Stat label="Safe to remove" dot="bg-done" value={formatBytes(sum(safe))} note={items(safe.length)} />
        <Stat label="Needs review" dot="bg-needs" value={formatBytes(sum(review))} note={items(review.length)} />
        <Stat label="Not scanned" value={notScanned == null ? "—" : formatBytes(notScanned)} note={privateSkipped ? "system, apps & private folders" : "system & apps"} />
      </div>
      {disk && (
        <div className="flex items-center gap-3 border-t px-4 py-2.5">
          <div
            className="relative h-2 flex-1 overflow-hidden rounded-full"
            style={{ backgroundImage: stripes("var(--muted-foreground)", true) }}
            role="img"
            aria-label={`${formatBytes(disk.used)} used of ${formatBytes(disk.total)}`}
          >
            <div
              className={cn("absolute inset-y-0 left-0 rounded-full", isLow(disk) ? "bg-failed/80" : "bg-foreground/60")}
              style={{ width: `${usedPct}%` }}
            />
          </div>
          <span className="shrink-0 font-mono text-[11.5px] text-muted-foreground tabular">
            {formatBytes(disk.used)} used · {formatBytes(disk.free)} free of {formatBytes(disk.total)}
          </span>
          {isLow(disk) && (
            <span className="shrink-0 rounded-full border border-failed/40 px-2 py-0.5 text-[11px] text-failed">Almost full</span>
          )}
        </div>
      )}
    </section>
  );
}

/** "When to clean": one sentence for the disk and a hint for the biggest items. */
export function Guidance({ disk, recs, scan }: { disk: Disk | null; recs: Recommendation[]; scan: ScanInfo | null }) {
  const safeBytes = recs.filter((r) => r.tier === "safe").reduce((a, r) => a + r.bytes, 0);
  const hints = recs.slice(0, 3);
  const ageDays = scan ? Math.floor((Date.now() - Date.parse(scan.finishedAt)) / 86_400_000) : 0;
  return (
    <section className="rounded-lg border bg-card/60 px-4 py-3">
      <p className="micro-label">When to clean</p>
      {disk && <p className="mt-1.5 text-[13px] leading-5">{diskSentence(disk, safeBytes)}</p>}
      {ageDays >= 7 && (
        <p className="mt-1 text-[12.5px] text-needs">This scan is {ageDays} days old, so rescan for current numbers before cleaning.</p>
      )}
      {hints.length > 0 && (
        <ul className="mt-2 grid gap-x-6 gap-y-1 text-[12.5px] text-muted-foreground md:grid-cols-3">
          {hints.map((r) => (
            <li key={r.id} className="leading-5">
              <span className="text-foreground/85">{r.title}.</span> {r.when}
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
