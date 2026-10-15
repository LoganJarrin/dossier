/**
 * Squarified treemap layout (Bruls, Huizing & van Wijk, 2000). Pure and
 * dependency-free so it runs under `node --test` as well as in the app:
 * items are laid out largest first in rows along the shorter side, and a
 * row is closed as soon as adding the next item would make its worst aspect
 * ratio worse.
 */

export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface Placed<T> {
  item: T;
  rect: Rect;
}

/** Worst aspect ratio of a row of areas laid along a side of length `side`. */
export function worst(areas: number[], side: number): number {
  if (areas.length === 0 || side <= 0) return Infinity;
  const sum = areas.reduce((a, b) => a + b, 0);
  const max = Math.max(...areas);
  const min = Math.min(...areas);
  const s2 = sum * sum;
  const side2 = side * side;
  return Math.max((side2 * max) / s2, s2 / (side2 * min));
}

interface Entry<T> {
  item: T;
  area: number;
}

/** Place one finished row inside `rect`; returns the rows' rects and the rect left over. */
function layoutRow<T>(row: Entry<T>[], rect: Rect): { placed: Placed<T>[]; rest: Rect } {
  const sum = row.reduce((a, e) => a + e.area, 0);
  const placed: Placed<T>[] = [];
  if (rect.w >= rect.h) {
    // A column on the left, as wide as the row's area needs.
    const colW = rect.h > 0 ? sum / rect.h : 0;
    let y = rect.y;
    for (const e of row) {
      const h = colW > 0 ? e.area / colW : 0;
      placed.push({ item: e.item, rect: { x: rect.x, y, w: colW, h } });
      y += h;
    }
    return { placed, rest: { x: rect.x + colW, y: rect.y, w: Math.max(0, rect.w - colW), h: rect.h } };
  }
  // A row along the top.
  const rowH = rect.w > 0 ? sum / rect.w : 0;
  let x = rect.x;
  for (const e of row) {
    const w = rowH > 0 ? e.area / rowH : 0;
    placed.push({ item: e.item, rect: { x, y: rect.y, w, h: rowH } });
    x += w;
  }
  return { placed, rest: { x: rect.x, y: rect.y + rowH, w: rect.w, h: Math.max(0, rect.h - rowH) } };
}

/**
 * Lay `items` out inside `rect`, each with an area proportional to `value`.
 * Items with a value of zero or less are left out. Order of the result is
 * largest first.
 */
export function squarify<T>(items: readonly T[], value: (t: T) => number, rect: Rect): Placed<T>[] {
  const positive = items.filter((t) => value(t) > 0);
  const total = positive.reduce((a, t) => a + value(t), 0);
  const area = rect.w * rect.h;
  if (positive.length === 0 || total <= 0 || area <= 0) return [];
  const scale = area / total;
  const entries: Entry<T>[] = positive
    .map((item) => ({ item, area: value(item) * scale }))
    .sort((a, b) => b.area - a.area);

  const out: Placed<T>[] = [];
  let free: Rect = { ...rect };
  let row: Entry<T>[] = [];
  for (const e of entries) {
    const side = Math.min(free.w, free.h);
    const current = row.map((r) => r.area);
    if (row.length === 0 || worst([...current, e.area], side) <= worst(current, side)) {
      row = [...row, e];
      continue;
    }
    const done = layoutRow(row, free);
    out.push(...done.placed);
    free = done.rest;
    row = [e];
  }
  if (row.length > 0) out.push(...layoutRow(row, free).placed);
  return out;
}
