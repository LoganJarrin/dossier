import { useEffect, useMemo, useRef, useState, type CSSProperties, type KeyboardEvent, type MouseEvent } from "react";
import { cn } from "@/lib/utils";
import { stripes } from "@/modules/home/snapshot/parts";
import type { TreeNode } from "./api";
import { CATEGORY } from "./format";
import { reclaimState } from "./reclaim";
import { squarify, type Placed, type Rect } from "./squarify";
import { formatBytes } from "@/lib/format";

export type Mode = "category" | "cleanup";

const GAP = 3;
/** Room a tile needs before it shows its own children inside. */
const NEST_MIN_W = 120;
const NEST_MIN_H = 84;
const HEADER = 24;

interface TileProps {
  placed: Placed<TreeNode>;
  recPaths: readonly string[];
  mode: Mode;
  nested: boolean;
  onOpen: (chain: TreeNode[]) => void;
}

function useSize<T extends HTMLElement>() {
  const ref = useRef<T>(null);
  const [size, setSize] = useState({ w: 0, h: 0 });
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const ro = new ResizeObserver(([entry]) => {
      const r = entry.contentRect;
      setSize({ w: Math.floor(r.width), h: Math.floor(r.height) });
    });
    ro.observe(el);
    return () => ro.disconnect();
  }, []);
  return { ref, size };
}

const canOpen = (n: TreeNode) => n.isDir && !n.other && (n.children?.length ?? 0) > 0;

function tileStyle(n: TreeNode, rect: Rect): CSSProperties {
  const color = CATEGORY[n.category].color;
  return {
    left: rect.x + GAP / 2,
    top: rect.y + GAP / 2,
    width: Math.max(0, rect.w - GAP),
    height: Math.max(0, rect.h - GAP),
    background: `color-mix(in oklch, ${color} ${n.other ? 7 : 14}%, var(--card))`,
    borderColor: `color-mix(in oklch, ${color} ${n.other ? 22 : 42}%, transparent)`,
  };
}

function Tile({ placed, recPaths, mode, nested, onOpen }: TileProps) {
  const { item: n, rect } = placed;
  const w = rect.w - GAP;
  const h = rect.h - GAP;
  const reclaim = reclaimState(n, recPaths);
  const dim = mode === "cleanup" && reclaim === "none";
  const showInner = !nested && canOpen(n) && w >= NEST_MIN_W && h >= NEST_MIN_H;
  const inner = useMemo(
    () =>
      showInner
        ? squarify(n.children ?? [], (c) => c.bytes, { x: 4, y: HEADER, w: Math.max(0, w - 8), h: Math.max(0, h - HEADER - 4) })
        : [],
    [showInner, n.children, w, h],
  );
  const label = w >= 56 && h >= 20;
  const bigNumber = !showInner && w >= 110 && h >= 72;
  const clickable = canOpen(n);
  // Tiles nest, so they are divs with a button role rather than nested <button>s.
  const open = (e: MouseEvent | KeyboardEvent) => {
    e.stopPropagation();
    onOpen([n]);
  };
  return (
    <div
      role={clickable ? "button" : undefined}
      tabIndex={clickable ? 0 : undefined}
      title={`${n.name} · ${formatBytes(n.bytes)} · ${CATEGORY[n.category].label}`}
      onClick={clickable ? open : undefined}
      onKeyDown={clickable ? (e) => (e.key === "Enter" || e.key === " ") && open(e) : undefined}
      className={cn(
        "absolute overflow-hidden rounded-md border text-left transition-[opacity,filter] duration-200",
        clickable && "cursor-pointer hover:brightness-125",
        dim && "opacity-25",
      )}
      style={tileStyle(n, rect)}
    >
      {reclaim === "full" && (
        <span aria-hidden className="pointer-events-none absolute inset-0" style={{ backgroundImage: stripes("var(--status-done)", true) }} />
      )}
      {label && (
        <span className="relative flex items-baseline gap-2 px-1.5 pt-1 text-[11.5px] leading-4">
          <span className={cn("truncate", n.other ? "text-muted-foreground" : "text-foreground/90")}>{n.name}</span>
          {!bigNumber && w >= 120 && (
            <span className="ml-auto shrink-0 font-mono text-[10.5px] text-muted-foreground tabular">{formatBytes(n.bytes)}</span>
          )}
        </span>
      )}
      {bigNumber && (
        <span className="absolute bottom-1.5 left-2 font-mono text-[15px] font-medium text-foreground/90 tabular">
          {formatBytes(n.bytes)}
        </span>
      )}
      {inner.map((p) => (
        <Tile
          key={`${p.item.path}:${p.item.name}`}
          placed={p}
          recPaths={recPaths}
          mode={mode}
          nested
          onOpen={(chain) => onOpen([n, ...chain])}
        />
      ))}
    </div>
  );
}

/** A squarified treemap of `node`'s children, two levels deep, filling its box. */
export function Treemap({
  node,
  recPaths,
  mode,
  onOpen,
}: {
  node: TreeNode;
  recPaths: readonly string[];
  mode: Mode;
  onOpen: (chain: TreeNode[]) => void;
}) {
  const { ref, size } = useSize<HTMLDivElement>();
  const tiles = useMemo(
    () => squarify(node.children ?? [], (c) => c.bytes, { x: 0, y: 0, w: size.w, h: size.h }),
    [node, size.w, size.h],
  );
  return (
    <div ref={ref} className="relative h-full min-h-0 w-full" role="group" aria-label={`Contents of ${node.name}`}>
      {tiles.map((p) => (
        <Tile key={`${p.item.path}:${p.item.name}`} placed={p} recPaths={recPaths} mode={mode} nested={false} onOpen={onOpen} />
      ))}
      {size.w > 0 && tiles.length === 0 && (
        <p className="absolute inset-0 grid place-items-center text-[12.5px] text-muted-foreground">
          This folder has nothing large enough to show.
        </p>
      )}
    </div>
  );
}
