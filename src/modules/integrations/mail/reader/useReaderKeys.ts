import { useEffect, useState } from "react";

/** Tracks a CSS media query, e.g. whether the window is wide enough for a split view. */
export function useMediaQuery(query: string): boolean {
  const [matches, setMatches] = useState(() => window.matchMedia(query).matches);
  useEffect(() => {
    const mql = window.matchMedia(query);
    const onChange = () => setMatches(mql.matches);
    onChange();
    mql.addEventListener("change", onChange);
    return () => mql.removeEventListener("change", onChange);
  }, [query]);
  return matches;
}

function isTyping(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  return target.isContentEditable || /^(INPUT|TEXTAREA|SELECT)$/.test(target.tagName);
}

/**
 * While the reader is open: J or ↓ for the next message, K or ↑ for the
 * previous one, Esc to close. Keys typed into fields are left alone, and
 * keys pressed inside the email itself stay in its iframe.
 */
export function useReaderKeys(enabled: boolean, onStep: (delta: 1 | -1) => void, onClose: () => void) {
  useEffect(() => {
    if (!enabled) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.defaultPrevented || e.metaKey || e.ctrlKey || e.altKey || isTyping(e.target)) return;
      if (e.key === "Escape") {
        onClose();
      } else if (e.key === "j" || e.key === "ArrowDown") {
        e.preventDefault();
        onStep(1);
      } else if (e.key === "k" || e.key === "ArrowUp") {
        e.preventDefault();
        onStep(-1);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [enabled, onStep, onClose]);
}
