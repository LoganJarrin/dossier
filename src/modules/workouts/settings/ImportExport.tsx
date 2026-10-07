import { useState } from "react";
import { open, save } from "@tauri-apps/plugin-dialog";
import { FileJson, Upload } from "lucide-react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { errorMessage, today } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { api, useImportHistory, useWorkoutsMutation } from "../api";
import type { ImportReport } from "../types";

type Mode = "replace" | "merge";

function ModeToggle({ mode, setMode }: { mode: Mode; setMode: (m: Mode) => void }) {
  return (
    <div className="inline-flex rounded-md border p-0.5">
      {(["replace", "merge"] as Mode[]).map((m) => (
        <button key={m} type="button" onClick={() => setMode(m)}
          className={cn("rounded px-2.5 py-0.5 text-[12px] capitalize text-muted-foreground", mode === m && "bg-accent text-foreground")}>
          {m}
        </button>
      ))}
    </div>
  );
}

function Report({ r }: { r: ImportReport }) {
  return (
    <div className="mt-2 rounded-md border bg-card p-2.5 text-[12px]">
      <p className="font-mono tabular">
        {Object.entries(r.counts).map(([k, v]) => `${k} ${v}`).join(" · ") || "nothing imported"}
      </p>
      {r.warnings.length > 0 && (
        <ul className="mt-1.5 max-h-32 list-disc overflow-y-auto pl-4 text-muted-foreground">
          {r.warnings.slice(0, 50).map((w, i) => <li key={i}>{w}</li>)}
        </ul>
      )}
    </div>
  );
}

export function ImportPanel() {
  const [mode, setMode] = useState<Mode>("replace");
  const [url, setUrl] = useState("");
  const [space, setSpace] = useState("me");
  const [report, setReport] = useState<ImportReport | null>(null);
  const history = useImportHistory();
  const fromFile = useWorkoutsMutation(api.importJson, "Imported the backup.");
  const fromNeon = useWorkoutsMutation(api.importNeon, "Imported from the database.");
  // One import at a time: two replacing imports would wipe each other.
  const importing = fromFile.isPending || fromNeon.isPending;

  const pickFile = async () => {
    try {
      const path = await open({ multiple: false, directory: false, filters: [{ name: "JSON backup", extensions: ["json"] }] });
      if (typeof path === "string") {
        setReport(null);
        fromFile.mutate({ path, mode }, { onSuccess: setReport });
      }
    } catch (e) {
      toast.error(errorMessage(e));
    }
  };
  const runNeon = () => {
    setReport(null);
    fromNeon.mutate({ databaseUrl: url, space: space.trim() || "me", mode }, {
      onSuccess: (r) => {
        setUrl("");
        setReport(r);
      },
    });
  };

  return (
    <div className="space-y-4">
      <p className="text-[12.5px] leading-relaxed text-muted-foreground">
        Bring your training history in from a JSON export or a Postgres database. Replace wipes Training's logs, program versions and bodyweight and
        loads the backup in their place, while merge keeps what's here and lets each imported day overwrite the same
        day. Diet plans, rotation pools and your habit list are kept either way.
      </p>
      <div className="flex items-center gap-3">
        <span className="text-[12.5px]">Mode</span>
        <ModeToggle mode={mode} setMode={setMode} />
      </div>
      <div>
        <Button size="sm" variant="outline" disabled={importing} onClick={pickFile}>
          <FileJson /> {fromFile.isPending ? "Importing…" : "Import backup (.json)…"}
        </Button>
        <p className="mt-1 text-[12px] text-muted-foreground">
          Pick a JSON export in the same format as the backup Export writes below.
        </p>
      </div>
      <div className="space-y-1.5">
        <span className="text-[12.5px]">Import from a Postgres database</span>
        <div className="flex flex-wrap gap-1.5">
          <Input type="password" autoComplete="off" spellCheck={false} value={url} onChange={(e) => setUrl(e.target.value)}
            placeholder="postgresql://user:password@host/database?sslmode=require" className="h-8 min-w-[280px] flex-1 font-mono text-[12px]" />
          <Input value={space} onChange={(e) => setSpace(e.target.value.replace(/[^a-zA-Z0-9_-]/g, ""))}
            aria-label="Sync space" className="h-8 w-24 font-mono text-[12px]" />
          <Button size="sm" disabled={!url.trim() || importing} onClick={runNeon}>
            <Upload /> {fromNeon.isPending ? "Reading…" : "Import"}
          </Button>
        </div>
        <p className="text-[12px] text-muted-foreground">
          This runs one read-only query against the app_state table for that sync space. The connection string is used
          for this request only and is never saved or logged.
        </p>
      </div>
      {report && <Report r={report} />}
      {!!history.data?.length && (
        <div className="text-[11.5px] text-muted-foreground">
          {history.data.slice(0, 3).map((h) => (
            <p key={h.id} className="font-mono tabular">
              {h.importedAt.slice(0, 16).replace("T", " ")} · {h.source} · {h.mode} · {(h.counts as { sets?: number } | null)?.sets ?? 0} sets
              {h.warnings ? ` · ${h.warnings} warnings` : ""}
            </p>
          ))}
        </div>
      )}
    </div>
  );
}

export function ExportPanel() {
  const [busy, setBusy] = useState(false);
  const run = async (kind: "json" | "sets" | "bodyweight") => {
    if (busy) return;
    setBusy(true);
    try {
      const ext = kind === "json" ? "json" : "csv";
      const name = kind === "json" ? `training-${today()}.json` : `training-${kind}-${today()}.csv`;
      const path = await save({ defaultPath: name, filters: [{ name: ext.toUpperCase(), extensions: [ext] }] });
      if (!path) return;
      if (kind === "json") await api.exportJson(path);
      else await api.exportCsv({ kind, path });
      toast.success("Exported.");
    } catch (e) {
      toast.error(errorMessage(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <div>
      <div className="flex flex-wrap gap-2">
        <Button size="sm" variant="outline" disabled={busy} onClick={() => run("json")}>Backup (.json)</Button>
        <Button size="sm" variant="outline" disabled={busy} onClick={() => run("sets")}>Sets (.csv)</Button>
        <Button size="sm" variant="outline" disabled={busy} onClick={() => run("bodyweight")}>Bodyweight (.csv)</Button>
      </div>
      <p className="mt-1.5 text-[12px] text-muted-foreground">
        The JSON backup uses the same format the import reads, so it can be imported back here.
      </p>
    </div>
  );
}
