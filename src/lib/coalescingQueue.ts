/**
 * Serialise writes per key so they commit in call order. At most one write is
 * in flight and one waits per key; calls made while one waits merge into it
 * (later fields win), so only the latest value of each field is written.
 * A failed write rejects its own callers but never blocks the next one.
 */
export function coalescingQueue<P extends object, R>(write: (key: string, patch: P) => Promise<R>) {
  const tails = new Map<string, Promise<unknown>>();
  const waiting = new Map<string, { patch: P; promise: Promise<R> }>();
  return (key: string, patch: P): Promise<R> => {
    const queued = waiting.get(key);
    if (queued) {
      queued.patch = { ...queued.patch, ...patch };
      return queued.promise;
    }
    const prev = tails.get(key) ?? Promise.resolve();
    const slot = { patch } as { patch: P; promise: Promise<R> };
    slot.promise = prev.then(() => {
      waiting.delete(key);
      return write(key, slot.patch);
    });
    waiting.set(key, slot);
    const tail = slot.promise.catch(() => undefined);
    tails.set(key, tail);
    void tail.then(() => {
      if (tails.get(key) === tail) tails.delete(key);
    });
    return slot.promise;
  };
}
