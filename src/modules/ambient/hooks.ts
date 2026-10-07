import { useEffect, useRef, useState } from "react";
import { events } from "@/lib/bindings";
import { today } from "@/lib/ipc";
import { ambientApi, type Snapshot, type SubmitInput, type SubmitResult } from "./api";

/** The ambient snapshot, pushed by Rust after every refresh. */
export function useAmbientSnapshot(): Snapshot | null {
  const [snap, setSnap] = useState<Snapshot | null>(null);
  useEffect(() => {
    let alive = true;
    ambientApi
      .snapshot()
      .then((s) => alive && setSnap(s))
      .catch((e) => console.warn("ambient: snapshot failed", e));
    const off = events.ambientSnapshot.listen((e) => alive && setSnap(e.payload));
    return () => {
      alive = false;
      void off.then((f) => f());
    };
  }, []);
  return snap;
}

export function usePrefersReducedMotion(): boolean {
  const query = "(prefers-reduced-motion: reduce)";
  const [reduced, setReduced] = useState(() => window.matchMedia(query).matches);
  useEffect(() => {
    const mql = window.matchMedia(query);
    const onChange = () => setReduced(mql.matches);
    mql.addEventListener("change", onChange);
    return () => mql.removeEventListener("change", onChange);
  }, []);
  return reduced;
}

/**
 * Submit a capture line. `restart` begins a new session (the window was shown
 * again); an answer from an earlier session resolves to null instead of
 * landing on the new one.
 */
export function useCaptureSubmit() {
  const session = useRef(0);
  const [busy, setBusy] = useState(false);
  const restart = () => {
    session.current += 1;
    setBusy(false);
  };
  const submit = async (input: Omit<SubmitInput, "today">): Promise<SubmitResult | null> => {
    const s = session.current;
    setBusy(true);
    try {
      const r = await ambientApi.captureSubmit({ ...input, today: today() });
      return s === session.current ? r : null;
    } catch (e) {
      if (s === session.current) throw e;
      return null;
    } finally {
      if (s === session.current) setBusy(false);
    }
  };
  return { submit, busy, restart };
}
