import { openUrl } from "@tauri-apps/plugin-opener";
import type { ResourceLink } from "../api";

/** Links open in the system browser, never inside the app webview. */
export function LinkList({ links }: { links: ResourceLink[] }) {
  return (
    <ul className="my-1 space-y-1 text-[13px]">
      {links.map((l) => (
        <li key={l.id}>
          <a
            href={l.url}
            onClick={(e) => {
              e.preventDefault();
              void openUrl(l.url);
            }}
            className="underline decoration-hairline underline-offset-2 hover:decoration-foreground"
          >
            {l.label}
          </a>
          {l.note !== "" && <span className="text-muted-foreground"> — {l.note}</span>}
        </li>
      ))}
    </ul>
  );
}
