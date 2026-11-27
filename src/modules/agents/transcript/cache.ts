/**
 * A run's transcript as the client caches it: items oldest first, an
 * itemId → ordinal index, and the paging cursor. Every change makes a new
 * object for the changed item's slot and the array only; other items keep
 * their identity so memoised rows skip work. Pure and import-free, so
 * `node --test` can run it.
 */

export interface ItemLike {
  itemId: string;
  /** Sort key within the run; fixed once the item exists. */
  ordinal: number;
}

export interface Transcript<T extends ItemLike> {
  /** Ascending by ordinal. */
  items: readonly T[];
  /** itemId → ordinal for every item in `items`. */
  byId: ReadonlyMap<string, number>;
  /** Older items exist before `items[0]`. */
  hasMore: boolean;
  /** The first item's ordinal: the cursor for "Load earlier" (null when empty). */
  oldestOrdinal: number | null;
}

export function fromPage<T extends ItemLike>(items: readonly T[], hasMore: boolean): Transcript<T> {
  return {
    items,
    byId: new Map(items.map((it) => [it.itemId, it.ordinal])),
    hasMore,
    oldestOrdinal: items.length ? items[0].ordinal : null,
  };
}

/** First index whose ordinal is >= `ordinal`. */
function lowerBound(items: readonly ItemLike[], ordinal: number): number {
  let lo = 0;
  let hi = items.length;
  while (lo < hi) {
    const mid = (lo + hi) >>> 1;
    if (items[mid].ordinal < ordinal) lo = mid + 1;
    else hi = mid;
  }
  return lo;
}

function indexOf(items: readonly ItemLike[], itemId: string, ordinal: number): number {
  const i = lowerBound(items, ordinal);
  for (let j = i; j < items.length && items[j].ordinal === ordinal; j++) {
    if (items[j].itemId === itemId) return j;
  }
  return items.findIndex((it) => it.itemId === itemId);
}

/**
 * One item added or changed: replaced in place when known, otherwise
 * inserted in ordinal order (usually appended). An unknown item older than
 * the loaded window while older pages remain is left for "Load earlier",
 * so the cursor never skips the gap.
 */
export function patchItem<T extends ItemLike>(t: Transcript<T>, item: T): Transcript<T> {
  const known = t.byId.get(item.itemId);
  if (known !== undefined) {
    const i = indexOf(t.items, item.itemId, known);
    if (i < 0) return t;
    const items = t.items.slice();
    items[i] = item;
    return { ...t, items };
  }
  if (t.hasMore && t.oldestOrdinal !== null && item.ordinal < t.oldestOrdinal) return t;
  const last = t.items[t.items.length - 1];
  const at = !last || item.ordinal >= last.ordinal ? t.items.length : lowerBound(t.items, item.ordinal);
  const items = at === t.items.length ? [...t.items, item] : [...t.items.slice(0, at), item, ...t.items.slice(at)];
  const byId = new Map(t.byId);
  byId.set(item.itemId, item.ordinal);
  return { ...t, items, byId, oldestOrdinal: items[0].ordinal };
}

/**
 * Put an older page in front. `requestedBefore` is the cursor the page was
 * fetched with; if the window moved since, the page is dropped.
 */
export function prependPage<T extends ItemLike>(t: Transcript<T>, requestedBefore: number | null, page: readonly T[], hasMore: boolean): Transcript<T> {
  if (t.oldestOrdinal !== requestedBefore) return t;
  const older = page.filter((it) => !t.byId.has(it.itemId) && (requestedBefore === null || it.ordinal < requestedBefore));
  if (!older.length) return { ...t, hasMore };
  const items = [...older, ...t.items];
  const byId = new Map(t.byId);
  for (const it of older) byId.set(it.itemId, it.ordinal);
  return { items, byId, hasMore, oldestOrdinal: items[0].ordinal };
}

/** A fetched first page with the live items that arrived while it was in flight; a live item wins a clash. */
export function withLive<T extends ItemLike>(t: Transcript<T>, live: readonly T[]): Transcript<T> {
  return live.reduce((acc, it) => patchItem(acc, it), t);
}
