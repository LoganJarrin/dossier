import { useEffect, useRef, useState } from "react";
import type { BackendEvent } from "./ipc";

/** Re-render every `intervalMs` so countdowns and "today" stay current. */
export function useNow(intervalMs = 60_000): Date {
  const [now, setNow] = useState(() => new Date());
  useEffect(() => {
    const t = setInterval(() => setNow(new Date()), intervalMs);
    return () => clearInterval(t);
  }, [intervalMs]);
  return now;
}

/** The value after it has stopped changing for `ms`. */
export function useDebounced<T>(value: T, ms: number): T {
  const [v, setV] = useState(value);
  useEffect(() => {
    const t = setTimeout(() => setV(value), ms);
    return () => clearTimeout(t);
  }, [value, ms]);
  return v;
}

/**
 * Subscribe to a generated backend event (`events.*` in bindings.ts) for the
 * lifetime of the component. The handler's payload type comes from the event.
 */
export function useBackendEvent<T>(event: BackendEvent<T>, handler: (payload: NoInfer<T>) => void) {
  const ref = useRef(handler);
  ref.current = handler;
  useEffect(() => {
    const off = event.listen((e) => ref.current(e.payload));
    return () => void off.then((f) => f());
  }, [event]);
}
