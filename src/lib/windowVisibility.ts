import { focusManager } from "@tanstack/react-query";
import { getCurrentWindow } from "@tauri-apps/api/window";

/**
 * Pause interval refetches while the main window is hidden or minimized.
 * Closing it only hides it (ambient/mod.rs), which the webview may not report
 * as a visibility change, so the window is asked directly whenever it loses
 * focus. Losing focus to another app while still on screen pauses nothing.
 */
export function pauseQueriesWhileHidden(): void {
  const win = getCurrentWindow();
  let hidden = false;
  const setHidden = (next: boolean) => {
    if (next === hidden) return;
    hidden = next;
    // `undefined` hands back to TanStack's own document-visibility check
    // (and refetches stale queries, as coming back into view should).
    focusManager.setFocused(next ? false : undefined);
  };
  void win
    .onFocusChanged(({ payload: focused }) => {
      if (focused) {
        setHidden(false);
        return;
      }
      void Promise.all([win.isVisible(), win.isMinimized()])
        .then(([visible, minimized]) => setHidden(!visible || minimized))
        .catch((e: unknown) => console.warn("window visibility check failed", e));
    })
    .catch((e: unknown) => console.warn("window focus listener failed", e));
}
