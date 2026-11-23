// Quick capture and the tutor log only ever append blocks to a page. When a
// save is refused because the page changed meanwhile, the open edit wins and
// the blocks appended since its base are added after it.

type Block = { id?: unknown };

function blocks(json: string): Block[] {
  try {
    const v: unknown = JSON.parse(json);
    return Array.isArray(v) ? (v as Block[]) : [];
  } catch {
    return [];
  }
}

const ids = (list: Block[]) => new Set(list.map((b) => b.id).filter((id) => id !== undefined));

/** The blocks `latest` gained since `base` that `local` doesn't have (blocks deleted locally stay deleted). */
export function appendedSince(base: string, local: string, latest: string): Block[] {
  const known = new Set([...ids(blocks(base)), ...ids(blocks(local))]);
  return blocks(latest).filter((b) => b.id === undefined || !known.has(b.id));
}

/** `local` plus the blocks `latest` gained since `base`. */
export function mergeAppended(base: string, local: string, latest: string): string {
  const added = appendedSince(base, local, latest);
  return added.length === 0 ? local : JSON.stringify([...blocks(local), ...added]);
}
