import { useQuery } from "@tanstack/react-query";
import { getVersion } from "@tauri-apps/api/app";
import { openExternal } from "@/lib/open";

const T3CODE_URL = "https://github.com/pingdotgg/t3code";

function ExternalLink({ href, children }: { href: string; children: string }) {
  return (
    <button
      type="button"
      onClick={() => openExternal(href)}
      className="text-foreground underline decoration-muted-foreground/40 underline-offset-2 hover:decoration-foreground"
    >
      {children}
    </button>
  );
}

export function AboutSettings() {
  const version = useQuery({ queryKey: ["core", "version"], queryFn: getVersion, staleTime: Infinity });
  return (
    <div className="space-y-3 text-[13px] leading-relaxed">
      <p className="text-muted-foreground">
        Dossier {version.data ? <span className="tabular">{version.data}</span> : null} is a personal, local-first
        desktop app built with Tauri, Rust and React.
      </p>
      <div className="rounded-md border p-3">
        <p className="micro-label mb-1">Credits</p>
        <p className="text-muted-foreground">
          The way Dossier runs coding agents is inspired by{" "}
          <ExternalLink href={T3CODE_URL}>T3 Code</ExternalLink> from T3 Tools. Features taken from it, such as typed
          transcript items, paged history, session-wide approvals and head-checked merges, were rewritten from scratch
          in Rust for Dossier. T3 Code is MIT-licensed, and Dossier is not affiliated with or endorsed by T3 Tools.
        </p>
      </div>
    </div>
  );
}
