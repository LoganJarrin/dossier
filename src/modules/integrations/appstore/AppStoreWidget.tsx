import { Link } from "react-router";
import { ExternalLink, Smartphone } from "lucide-react";
import { Empty, Widget } from "@/components/dossier/Widget";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";
import { useJobStatus } from "../api";
import { openExternal } from "@/lib/open";
import { useAscCheckNow, useAscStatus, type AscSnapshot } from "./api";
import { checkedLabel, toneClass, type Tone } from "./format";

function Chip({ tone, children }: { tone: Tone; children: string }) {
  return <span className={cn("rounded px-1.5 py-0.5 text-[11px] font-medium", toneClass(tone))}>{children}</span>;
}

function AppRow({ s }: { s: AscSnapshot }) {
  const build = s.builds[0];
  return (
    <li className="space-y-1 rounded-md px-2 py-1.5">
      <div className="flex flex-wrap items-center gap-2 text-[13px]">
        <span className="font-medium">{s.app.name}</span>
        {s.version ? (
          <>
            <span className="font-mono tabular text-muted-foreground">{s.version.versionString}</span>
            {s.versionLabel && <Chip tone={s.versionTone}>{s.versionLabel}</Chip>}
          </>
        ) : (
          <span className="text-[12px] text-muted-foreground">No App Store version yet</span>
        )}
        {s.liveVersion && <span className="text-[12px] text-faint">Live: {s.liveVersion}</span>}
      </div>
      {build && (
        <div className="flex flex-wrap items-center gap-2 text-[12px] text-muted-foreground">
          {s.buildLabel && <Chip tone={s.buildTone}>{s.buildLabel}</Chip>}
          {build.marketingVersion && <span className="font-mono tabular">for {build.marketingVersion}</span>}
        </div>
      )}
      {s.note && <p className={cn("text-[12px]", s.versionTone === "failed" ? "text-failed" : "text-muted-foreground")}>{s.note}</p>}
      <button
        onClick={() => openExternal(s.connectUrl)}
        className="flex items-center gap-1 text-[11.5px] text-muted-foreground hover:text-foreground"
      >
        <ExternalLink className="size-3" /> Open in App Store Connect
      </button>
    </li>
  );
}

/** Home: each app's newest version and build from App Store Connect. */
export function AppStoreWidget() {
  const status = useAscStatus();
  const check = useAscCheckNow();
  const lastError = (useJobStatus().data?.jobs ?? []).find((j) => j.kind === "appstore")?.error ?? null;
  const data = status.data;
  const checked = checkedLabel(data?.checkedAt);
  const action = data?.ready ? (
    <Button size="xs" variant="ghost" disabled={check.isPending} onClick={() => check.mutate(undefined)}>
      Check now
    </Button>
  ) : undefined;

  return (
    <Widget title="App Store" icon={Smartphone} count={data?.apps.length || undefined} action={action}>
      {!data ? null : !data.ready ? (
        <Empty>
          Add an App Store Connect API key in{" "}
          <Link to="/settings" className="text-foreground underline underline-offset-4">
            Settings
          </Link>{" "}
          to see each app’s review status and latest build here. The steps are listed under Connected accounts.
        </Empty>
      ) : data.apps.length === 0 ? (
        <Empty>{lastError ?? "No apps checked yet. The first check runs a minute or two after launch."}</Empty>
      ) : (
        <div className="space-y-1.5">
          <ul className="-mx-2">
            {data.apps.map((s) => (
              <AppRow key={s.app.id} s={s} />
            ))}
          </ul>
          {lastError && <p className="text-[12px] text-failed">The last check failed: {lastError}</p>}
          {checked && <p className="text-[11.5px] text-faint">Last checked {checked}.</p>}
        </div>
      )}
    </Widget>
  );
}
