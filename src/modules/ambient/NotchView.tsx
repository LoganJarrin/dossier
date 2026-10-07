import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { motion } from "motion/react";
import { CalendarClock, MailWarning, Video } from "lucide-react";
import { events } from "@/lib/bindings";
import { errorMessage } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { ambientApi, minutesUntil, relativeLabel, type AgentBrief, type AutomationFired, type NotchLayout, type Snapshot } from "./api";
import { useAmbientSnapshot, useCaptureSubmit, usePrefersReducedMotion } from "./hooks";
import { useBackendEvent } from "@/lib/hooks";
import { useNow } from "@/lib/hooks";

/** Countdowns appear on the pill once an event is this close. */
const SOON_MINUTES = 30;
const MAX_ROWS = 2;
const FLASH_MS = 1600;
/** Rust keeps the box open for 6 s; the line stays a little longer. */
const AUTOMATION_MS = 6500;

/** Spring in like the Dynamic Island; fold faster than Rust shrinks the panel (340 ms). */
const EXPAND = { type: "spring", duration: 0.5, bounce: 0.22 } as const;
const COLLAPSE = { type: "spring", duration: 0.28, bounce: 0 } as const;
const INSTANT = { duration: 0 } as const;

function Dot({ tone, pulse }: { tone: "needs" | "running"; pulse?: boolean }) {
  return (
    <span
      className={cn(
        "inline-block size-[6px] shrink-0 rounded-full",
        tone === "needs" ? "bg-amber-400" : "bg-sky-400",
        pulse && "motion-safe:animate-pulse",
      )}
    />
  );
}

/** Tiny indicators on the collapsed pill: left ear status, right ear countdown. */
function Indicators({
  snap,
  layout,
  now,
  fired,
}: {
  snap: Snapshot | null;
  layout: NotchLayout;
  now: number;
  fired: boolean;
}) {
  const needs = snap?.needsYou.length ?? 0;
  const quiet = snap?.quiet ?? false;
  // Quiet hours: running agents and event countdowns stay out of sight; needs-you still shows.
  const running = quiet ? 0 : (snap?.running.length ?? 0);
  const soon = snap?.nextEvent && !quiet ? minutesUntil(snap.nextEvent.startAt, now) : null;
  const countdown = soon !== null && soon <= SOON_MINUTES ? `${soon}m` : null;
  const earStyle = layout.hasNotch ? { width: layout.ear, height: layout.safeTop } : undefined;
  return (
    <div
      className={cn(
        "flex h-full justify-between font-mono text-[9px] tabular text-white/85",
        layout.hasNotch ? "items-start" : "items-center px-2.5",
      )}
    >
      <span className="flex items-center justify-center gap-0.5" style={earStyle}>
        {needs > 0 ? <Dot tone="needs" /> : running > 0 || (fired && !quiet) ? <Dot tone="running" pulse /> : null}
        {needs > 0 ? needs : running > 0 ? running : null}
      </span>
      <span className="flex items-center justify-center" style={earStyle}>
        {countdown}
      </span>
    </div>
  );
}

function AgentRow({ agent, tone, quiet }: { agent: AgentBrief; tone: "needs" | "running"; quiet?: boolean }) {
  return (
    <button
      onClick={() => void ambientApi.openThread(agent.threadId).catch((e) => console.warn(errorMessage(e)))}
      className={cn(
        "flex w-full items-center gap-1.5 rounded-md px-1.5 py-0.5 text-left hover:bg-white/10",
        quiet && tone === "running" && "opacity-50",
      )}
    >
      <Dot tone={tone} pulse={tone === "running" && !quiet} />
      <span className="min-w-0 flex-1 truncate text-[11.5px] text-white/90">{agent.title}</span>
      <span className="shrink-0 font-mono text-[10px] text-white/45">{tone === "needs" ? "needs you" : agent.repoName}</span>
    </button>
  );
}

function CaptureField() {
  const [text, setText] = useState("");
  const [flash, setFlash] = useState<{ ok: boolean; message: string } | null>(null);
  const { submit: send, busy } = useCaptureSubmit();
  const releaseTimer = useRef<number | null>(null);
  // Folding the notch unmounts this field; a pending release must not then
  // fold a notch the owner opened again.
  useEffect(() => () => {
    if (releaseTimer.current !== null) window.clearTimeout(releaseTimer.current);
  }, []);

  useEffect(() => {
    if (!flash) return;
    const id = window.setTimeout(() => setFlash(null), FLASH_MS);
    return () => window.clearTimeout(id);
  }, [flash]);

  const submit = async () => {
    if (!text.trim() || busy) return;
    try {
      const r = await send({ text });
      if (!r) return;
      if (r.status === "choose") {
        const names = r.choices.map((c) => c.name).join(", ");
        setFlash({ ok: false, message: `Which one: ${names}? Add more of the name.` });
        return;
      }
      setText("");
      setFlash({ ok: true, message: r.message });
      releaseTimer.current = window.setTimeout(() => void ambientApi.notchRelease(), FLASH_MS);
    } catch (e) {
      setFlash({ ok: false, message: errorMessage(e) });
    }
  };

  const onKey = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.key === "Enter") {
      e.preventDefault();
      void submit();
    } else if (e.key === "Escape") {
      e.currentTarget.blur();
      void ambientApi.notchRelease();
    }
  };

  if (flash) {
    return (
      <div className={cn("flex h-7 items-center rounded-lg px-2.5 text-[11.5px]", flash.ok ? "text-emerald-300" : "text-red-300")}>
        <span className="truncate">{flash.message}</span>
      </div>
    );
  }
  return (
    <input
      value={text}
      onChange={(e) => setText(e.target.value)}
      onKeyDown={onKey}
      disabled={busy}
      spellCheck={false}
      placeholder="Quick capture · > agent task · ! bench 80x8"
      className="h-7 w-full rounded-lg bg-white/10 px-2.5 text-[11.5px] text-white outline-none placeholder:text-white/35 focus:bg-white/15"
    />
  );
}

/** The line a mail automation shows while the box is open for it. */
function AutomationLine({ fired }: { fired: AutomationFired }) {
  return (
    <div className="flex items-center gap-1.5 rounded-md bg-sky-400/15 px-1.5 py-0.5">
      <MailWarning className="size-3 shrink-0 text-sky-300" />
      <span className="min-w-0 flex-1 truncate text-[11.5px] text-white">{fired.summary}</span>
      <button
        onClick={() => void ambientApi.openThread(fired.threadId).catch((e) => console.warn(errorMessage(e)))}
        className="shrink-0 rounded-md bg-white/15 px-1.5 py-px text-[10.5px] text-white hover:bg-white/25"
      >
        Open
      </button>
    </div>
  );
}

function Expanded({ snap, now, fired }: { snap: Snapshot | null; now: number; fired: AutomationFired | null }) {
  const needs = snap?.needsYou ?? [];
  const running = snap?.running ?? [];
  const rows = [...needs.map((a) => ({ a, tone: "needs" as const })), ...running.map((a) => ({ a, tone: "running" as const }))];
  const shown = rows.slice(0, fired ? MAX_ROWS - 1 : MAX_ROWS);
  const more = rows.length - shown.length;
  const ev = snap?.nextEvent ?? null;
  return (
    <div className="flex h-full flex-col gap-1 px-2.5 pb-2 pt-1.5">
      <div className="min-h-0 flex-1 space-y-0.5">
        {fired && <AutomationLine fired={fired} />}
        {shown.length === 0 && !fired ? (
          <button onClick={() => void ambientApi.openMain()} className="px-1.5 py-0.5 text-[11.5px] text-white/45 hover:text-white/70">
            No agents running · open Dossier
          </button>
        ) : (
          shown.map(({ a, tone }) => <AgentRow key={a.threadId} agent={a} tone={tone} quiet={snap?.quiet} />)
        )}
        {more > 0 && (
          <button onClick={() => void ambientApi.openMain()} className="px-1.5 text-[10px] text-white/45 hover:text-white/70">
            +{more} more
          </button>
        )}
      </div>
      {ev && (
        <div className={cn("flex items-center gap-1.5 px-1.5 text-[11px] text-white/80", snap?.quiet && "opacity-50")}>
          <CalendarClock className="size-3 shrink-0 text-white/50" />
          <span className="min-w-0 flex-1 truncate">{ev.title}</span>
          <span className="shrink-0 font-mono text-[10px] tabular text-white/50">{relativeLabel(ev.startAt, now)}</span>
          {ev.link && (
            <button
              onClick={() => void ambientApi.openEvent().catch((e) => console.warn(errorMessage(e)))}
              className="flex shrink-0 items-center gap-1 rounded-md bg-white/12 px-1.5 py-px text-[10.5px] text-white hover:bg-white/20"
            >
              {ev.meetLink && <Video className="size-3" />}
              {ev.meetLink ? "Join" : "Open"}
            </button>
          )}
        </div>
      )}
      <CaptureField />
    </div>
  );
}

/** The latest automation, cleared a few seconds after it arrives. */
function useAutomationFlash(): AutomationFired | null {
  const [fired, setFired] = useState<AutomationFired | null>(null);
  useBackendEvent(events.agentsAutomation, setFired);
  useEffect(() => {
    if (!fired) return;
    const id = window.setTimeout(() => setFired(null), AUTOMATION_MS);
    return () => window.clearTimeout(id);
  }, [fired]);
  return fired;
}

const FALLBACK_LAYOUT: NotchLayout = {
  hasNotch: false,
  notchWidth: 0,
  safeTop: 0,
  ear: 18,
  lip: 0,
  collapsedWidth: 120,
  collapsedHeight: 22,
  expandedWidth: 330,
  expandedHeight: 124,
};

/** `notch.html`: the black box hanging from the notch. */
export function NotchView() {
  const snap = useAmbientSnapshot();
  const now = useNow(30_000).getTime();
  const reduced = usePrefersReducedMotion();
  const [layout, setLayout] = useState<NotchLayout>(FALLBACK_LAYOUT);
  const [expanded, setExpanded] = useState(false);
  const fired = useAutomationFlash();

  useEffect(() => {
    ambientApi
      .notchLayout()
      .then(setLayout)
      .catch((e) => console.warn("ambient: notch layout failed", e));
  }, []);
  useBackendEvent(events.ambientNotch, (s) => {
    setLayout(s.layout);
    setExpanded(s.expanded);
  });

  const width = expanded ? layout.expandedWidth : layout.collapsedWidth;
  const height = expanded ? layout.expandedHeight : layout.collapsedHeight;
  const radius = expanded ? 18 : layout.hasNotch ? 10 : 12;
  const transition = reduced ? INSTANT : expanded ? EXPAND : COLLAPSE;

  return (
    <div className="flex h-full w-full justify-center overflow-hidden">
      <motion.div
        initial={false}
        animate={{ width, height, borderBottomLeftRadius: radius, borderBottomRightRadius: radius }}
        transition={transition}
        className="relative overflow-hidden bg-black text-white"
        style={{ borderTopLeftRadius: layout.hasNotch ? 0 : radius, borderTopRightRadius: layout.hasNotch ? 0 : radius }}
      >
        <motion.div
          initial={false}
          animate={{ opacity: expanded ? 0 : 1 }}
          transition={reduced ? INSTANT : { duration: 0.12 }}
          className="pointer-events-none absolute inset-x-0 top-0"
          style={{ height: layout.collapsedHeight }}
        >
          <Indicators snap={snap} layout={layout} now={now} fired={fired !== null} />
        </motion.div>
        {expanded && (
          <motion.div
            initial={{ opacity: 0, y: reduced ? 0 : -6 }}
            animate={{ opacity: 1, y: 0 }}
            transition={reduced ? INSTANT : { delay: 0.08, duration: 0.2 }}
            className="absolute inset-x-0 bottom-0"
            style={{ top: layout.safeTop }}
          >
            <Expanded snap={snap} now={now} fired={fired} />
          </motion.div>
        )}
      </motion.div>
    </div>
  );
}
