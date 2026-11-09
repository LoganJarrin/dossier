import { openUrl } from "@tauri-apps/plugin-opener";
import { toast } from "sonner";
import { errorMessage } from "./ipc";

/** Open a link in the default browser; a failure shows as a toast. */
export function openExternal(url: string | null | undefined) {
  if (!url) return;
  openUrl(url).catch((e) => toast.error(errorMessage(e)));
}
