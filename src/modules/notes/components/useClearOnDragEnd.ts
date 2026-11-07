import { useEffect } from "react";

/**
 * Clear a drop highlight when any drag ends, including one cancelled with
 * Escape or dropped outside the tree, where no dragleave reaches the target.
 */
export function useClearOnDragEnd(active: boolean, set: (v: boolean) => void) {
  useEffect(() => {
    if (!active) return;
    const clear = () => set(false);
    window.addEventListener("dragend", clear);
    window.addEventListener("drop", clear);
    return () => {
      window.removeEventListener("dragend", clear);
      window.removeEventListener("drop", clear);
    };
  }, [active, set]);
}
