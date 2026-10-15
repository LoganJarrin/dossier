import { Link } from "react-router";
import { HardDrive } from "lucide-react";
import { Widget } from "@/components/dossier/Widget";
import { cn } from "@/lib/utils";
import { useStorageSummary } from "./api";
import { isLow } from "./format";
import { formatBytes } from "@/lib/format";

const STATUS_BELOW = 10e9;

/** Home: free space, what is safe to remove, and a link to clean up. */
export function StorageWidget() {
  const { data: s } = useStorageSummary();
  if (!s?.disk) return null;
  const { disk } = s;
  const low = isLow(disk);
  const pct = (disk.used / Math.max(1, disk.total)) * 100;
  return (
    <Widget
      title="Storage"
      icon={HardDrive}
      action={
        <Link to="/storage" className="text-[12px] text-muted-foreground hover:text-foreground">
          Clean up
        </Link>
      }
    >
      <p className="flex items-baseline gap-2">
        <span className={cn("font-mono text-[20px] font-light tabular", low && "text-failed")}>{formatBytes(disk.free)}</span>
        <span className="text-[12px] text-muted-foreground">free of {formatBytes(disk.total)}</span>
      </p>
      <div className="mt-2 h-1.5 overflow-hidden rounded-full bg-muted">
        <div className={cn("h-full rounded-full", low ? "bg-failed/80" : "bg-foreground/50")} style={{ width: `${pct}%` }} />
      </div>
      <p className="mt-2 text-[12px] text-muted-foreground">
        {s.scannedAt
          ? s.safeBytes > 0
            ? `${formatBytes(s.safeBytes)} is safe to remove right now.`
            : "Nothing large is safe to remove right now."
          : "Run a scan to see what is safe to remove."}
      </p>
    </Widget>
  );
}

/** Status bar: shown only when free space drops under 10 GB. */
export function StorageStatus() {
  const { data: s } = useStorageSummary();
  if (!s?.disk || s.disk.free >= STATUS_BELOW) return null;
  return (
    <Link to="/storage" className="flex items-center gap-1.5 text-needs hover:underline">
      <HardDrive className="size-3" />
      <span className="font-mono tabular">{formatBytes(s.disk.free)} free</span>
    </Link>
  );
}
