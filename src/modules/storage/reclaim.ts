/**
 * Which treemap tiles are reclaimable (pure, no imports so `node --test`
 * can run it). A tile is "full" when it lies inside a recommended path,
 * "partial" when a recommended path lies inside it, and "none" otherwise.
 */

export type Reclaim = "full" | "partial" | "none";

interface PathNode {
  path: string;
  other?: boolean;
}

const within = (path: string, root: string) => path === root || path.startsWith(`${root}/`);

export function reclaimState(node: PathNode, recPaths: readonly string[]): Reclaim {
  // An "Other" bucket carries its parent's path; it is never a whole folder.
  if (node.other) return recPaths.some((p) => within(p, node.path) && p !== node.path) ? "partial" : "none";
  if (recPaths.some((p) => within(node.path, p))) return "full";
  if (recPaths.some((p) => within(p, node.path))) return "partial";
  return "none";
}

/** The chain of nodes from `root` down to the node at `path` (inclusive), or just root. */
export function chainTo<T extends PathNode & { children?: T[] }>(root: T, path: string): T[] {
  const chain: T[] = [root];
  let cur: T = root;
  while (cur.path !== path) {
    const next: T | undefined = (cur.children ?? []).find((c) => !c.other && within(path, c.path));
    if (!next) break;
    chain.push(next);
    cur = next;
  }
  return chain;
}
