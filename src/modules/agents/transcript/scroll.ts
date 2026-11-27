import { useEffect, useLayoutEffect, useState, type RefObject } from "react";

/** How close to the end still counts as "at the bottom", in px. */
const AT_BOTTOM_PX = 48;

/**
 * Keep a scroller pinned to its end while its content grows (a streaming
 * run), until the owner scrolls up; scrolling back down pins it again.
 * Watches the scroller's first child, which holds the content.
 */
export function useStickToBottom(scrollEl: HTMLElement | null) {
  useEffect(() => {
    if (!scrollEl) return;
    let atBottom = true;
    const onScroll = () => {
      atBottom = scrollEl.scrollHeight - scrollEl.scrollTop - scrollEl.clientHeight < AT_BOTTOM_PX;
    };
    const ro = new ResizeObserver(() => {
      if (atBottom) scrollEl.scrollTop = scrollEl.scrollHeight;
    });
    ro.observe(scrollEl);
    if (scrollEl.firstElementChild) ro.observe(scrollEl.firstElementChild);
    scrollEl.addEventListener("scroll", onScroll, { passive: true });
    return () => {
      ro.disconnect();
      scrollEl.removeEventListener("scroll", onScroll);
    };
  }, [scrollEl]);
}

/**
 * Where `ref`'s element starts inside the scroller's content, kept current
 * as anything above it changes size (the virtual list's `scrollMargin`).
 */
export function useOffsetWithin(ref: RefObject<HTMLElement | null>, scrollEl: HTMLElement | null): number {
  const [offset, setOffset] = useState(0);
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el || !scrollEl) return;
    const measure = () => {
      const o = el.getBoundingClientRect().top - scrollEl.getBoundingClientRect().top + scrollEl.scrollTop;
      setOffset((prev) => (Math.abs(prev - o) < 0.5 ? prev : o));
    };
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(scrollEl.firstElementChild ?? scrollEl);
    return () => ro.disconnect();
  }, [ref, scrollEl]);
  return offset;
}
