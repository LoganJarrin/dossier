import { useState } from "react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import { errorMessage } from "@/lib/ipc";
import { controlApi, mcpAddCommand, useControlActions, useControlStatus, type ControlStatus } from "./api";

/** Settings → Local API: the opt-in loopback API, its MCP command and the shell CLI. */
export function ControlSettings() {
  const status = useControlStatus();
  const actions = useControlActions();
  const s = status.data;
  return (
    <div className="space-y-3 text-[12.5px]">
      <p className="text-muted-foreground">
        Scripts on this Mac and other Claude sessions can list your threads, start new ones, send follow-ups and wait for
        results through a local API that only listens on 127.0.0.1 and needs a token. Starts go through the same checks,
        usage guard and concurrency cap as the composer. Permission prompts are never answered through it; they still wait
        for you here.
      </p>
      <div className="flex items-start gap-3 rounded-md border px-3 py-2">
        <div className="min-w-0 flex-1">
          <p className="font-medium">Turn on the local API</p>
          <p className="text-[11.5px] text-muted-foreground">
            Turning it on creates a token in your keychain and writes the port and token to cli.json, readable only by you.
            Turning it off deletes both.
          </p>
        </div>
        <Switch
          checked={s?.enabled ?? false}
          onCheckedChange={(on) => actions.setEnabled.mutate(on)}
          disabled={!s || actions.busy}
          aria-label="Local API"
        />
      </div>
      {status.isError && <p className="text-failed">{errorMessage(status.error)}</p>}
      {s?.error && <p className="text-failed">{s.error}</p>}
      {s?.running && s.port != null && <Connection status={s} port={s.port} />}
      {s && <CliInstall status={s} />}
    </div>
  );
}

function Connection({ status, port }: { status: ControlStatus; port: number }) {
  const actions = useControlActions();
  const [token, setToken] = useState<string | null>(null);
  const reveal = async () => {
    try {
      setToken(await controlApi.reveal());
    } catch (e) {
      toast.error(errorMessage(e));
    }
  };
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(mcpAddCommand(port, token ?? (await controlApi.reveal())));
      toast.success("Copied the command");
    } catch (e) {
      toast.error(errorMessage(e));
    }
  };
  const rotate = () => {
    if (!window.confirm("Make a new token? Claude sessions you added with the current one stop working until you add Dossier to them again. The dossier command picks up the new token by itself.")) return;
    setToken(null);
    actions.rotate.mutate();
  };
  return (
    <div className="space-y-2 rounded-md border px-3 py-2">
      <p className="font-medium">Add Dossier to another Claude session</p>
      <p className="text-[11.5px] text-muted-foreground">
        Run this in the folder where you want Dossier's tools (dossier_list_threads, dossier_start_thread, dossier_send,
        dossier_wait, dossier_status). Don't add it with --scope user or from inside a repository Dossier runs agents in,
        because Dossier's own agents could then pick up the server and start threads themselves.
      </p>
      <pre className="selectable overflow-x-auto whitespace-pre-wrap break-all rounded bg-muted/60 p-2 font-mono text-[11px] leading-4">
        {mcpAddCommand(port, token ?? status.maskedToken ?? "")}
      </pre>
      <div className="flex flex-wrap gap-2">
        <Button size="sm" variant="outline" onClick={() => (token ? setToken(null) : void reveal())}>
          {token ? "Hide token" : "Reveal token"}
        </Button>
        <Button size="sm" variant="outline" onClick={() => void copy()}>Copy command</Button>
        <Button size="sm" variant="outline" onClick={rotate} disabled={actions.busy}>Rotate token</Button>
      </div>
      <p className="text-[11.5px] text-muted-foreground">
        Listening on 127.0.0.1:{port}. Local tools read the port and token from{" "}
        <span className="font-mono">{status.configPath ?? "cli.json"}</span>.
      </p>
    </div>
  );
}

const CLI_LABEL: Record<ControlStatus["cli"], string> = {
  missing: "not installed",
  installed: "installed",
  outdated: "an older version is installed",
  foreign: "another file is already there, so Dossier won't touch it",
};

function CliInstall({ status }: { status: ControlStatus }) {
  const actions = useControlActions();
  const canInstall = status.cli === "missing" || status.cli === "outdated";
  return (
    <div className="space-y-2 rounded-md border px-3 py-2">
      <p className="font-medium">dossier command</p>
      <p className="text-[11.5px] text-muted-foreground">
        A small shell script that calls the local API with curl: dossier threads, dossier start &lt;repo&gt; "&lt;prompt&gt;"
        --wait, dossier send &lt;thread&gt; "&lt;message&gt;" --wait and dossier status &lt;thread&gt;. It needs the local
        API turned on, and ~/.local/bin on your PATH.
      </p>
      <p className="font-mono text-[11.5px] text-muted-foreground">
        {status.cliPath ?? "~/.local/bin/dossier"} · {CLI_LABEL[status.cli]}
      </p>
      <Button size="sm" variant="outline" onClick={() => actions.installCli.mutate()} disabled={!canInstall || actions.busy}>
        {status.cli === "outdated" ? "Update dossier command" : "Install dossier command"}
      </Button>
    </div>
  );
}
