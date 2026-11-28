import { useEffect, useState } from "react";
import { createPortal } from "react-dom";
import { Quote } from "lucide-react";

interface Spot {
  x: number;
  y: number;
  text: string;
}

const quotableHost = (n: Node | null) => (n instanceof Element ? n : n?.parentElement ?? null)?.closest("[data-quotable]") ?? null;

/**
 * A small "Quote" button over a text selection inside assistant replies
 * (`data-quotable`) within `container`; it goes away on scroll, on a click
 * elsewhere, or when the selection is gone.
 */
export function QuoteButton({ container, onQuote }: { container: HTMLElement | null; onQuote: (text: string) => void }) {
  const [spot, setSpot] = useState<Spot | null>(null);

  useEffect(() => {
    if (!container) return;
    let frame = 0;
    const onUp = () => {
      cancelAnimationFrame(frame);
      // Read once the browser has settled the selection the mouseup made.
      frame = requestAnimationFrame(() => {
        const sel = window.getSelection();
        const text = sel?.toString().trim() ?? "";
        if (!sel || sel.rangeCount === 0 || !text) return setSpot(null);
        const range = sel.getRangeAt(0);
        const start = quotableHost(range.startContainer);
        const end = quotableHost(range.endContainer);
        if (!start || !end || !container.contains(start) || !container.contains(end)) return setSpot(null);
        const r = range.getBoundingClientRect();
        setSpot({ x: r.left + r.width / 2, y: r.top, text });
      });
    };
    const onDown = (e: MouseEvent) => {
      if (!(e.target instanceof Element && e.target.closest("[data-quote-button]"))) setSpot(null);
    };
    const onScroll = () => setSpot(null);
    // On the document, so a drag released outside the scroller still counts.
    document.addEventListener("mouseup", onUp);
    container.addEventListener("scroll", onScroll, { passive: true });
    document.addEventListener("mousedown", onDown);
    return () => {
      cancelAnimationFrame(frame);
      document.removeEventListener("mouseup", onUp);
      container.removeEventListener("scroll", onScroll);
      document.removeEventListener("mousedown", onDown);
    };
  }, [container]);

  if (!spot) return null;
  return createPortal(
    <button
      data-quote-button
      // Keep the selection while clicking.
      onMouseDown={(e) => e.preventDefault()}
      onClick={() => {
        onQuote(spot.text);
        setSpot(null);
        window.getSelection()?.removeAllRanges();
      }}
      style={{ left: spot.x, top: Math.max(4, spot.y - 32) }}
      className="fixed z-50 flex -translate-x-1/2 items-center gap-1 rounded-md border bg-popover px-2 py-1 text-[11.5px] text-popover-foreground shadow-md hover:bg-accent"
    >
      <Quote className="size-3" />Quote
    </button>,
    document.body,
  );
}
