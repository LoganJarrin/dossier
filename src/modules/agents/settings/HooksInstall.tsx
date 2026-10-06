import { useState } from "react";
import { Button } from "@/components/ui/button";
import { errorMessage } from "@/lib/ipc";
import { useHooksPreview, useInstallHooks } from "../hooks";

/** "Install hooks" with an exact-JSON preview before anything is written. */
export function HooksInstall() {
  const preview = useHooksPreview();
  const install = useInstallHooks();
  const [show, setShow] = useState(false);
  const p = preview.data;
  return (
    <div className="rounded-lg border bg-card p-4 text-[12.5px]">
      <p className="font-medium">Claude Code hooks</p>
      <p className="mt-1 text-muted-foreground">
        Dossier listens on a loopback port for Claude Code HTTP hooks (Stop, SessionEnd, Notification, PermissionRequest) so
        sessions started from claude.ai or the terminal show up in the "From claude.ai" widget. Installing merges one HTTP
        hook per event into your settings file and backs the file up first; nothing else in it changes.
      </p>
      {preview.isError && <p className="mt-2 text-failed">{errorMessage(preview.error)}</p>}
      {p && (
        <p className="mt-2 font-mono text-[11.5px] text-muted-foreground">
          {p.url} → {p.path} {p.installed ? <span className="text-done">· installed</span> : <span className="text-needs">· not installed</span>}
        </p>
      )}
      <div className="mt-3 flex gap-2">
        <Button size="sm" variant="outline" onClick={() => setShow(!show)} disabled={!p}>{show ? "Hide preview" : "Preview JSON"}</Button>
        <Button size="sm" onClick={() => install.mutate()} disabled={!p || install.isPending}>{p?.installed ? "Reinstall hooks" : "Install hooks"}</Button>
      </div>
      {show && p && (
        <pre className="selectable mt-3 max-h-80 overflow-auto rounded bg-muted/60 p-3 font-mono text-[11px] leading-4">{p.mergedJson}</pre>
      )}
    </div>
  );
}
