import { useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent } from "react";
import { Bot, Check, CornerDownLeft, Dumbbell, NotebookPen, type LucideIcon } from "lucide-react";
import { events } from "@/lib/bindings";
import { errorMessage } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { ambientApi, typedMode, type Candidate, type CaptureMode, type RepoChoice } from "./api";
import { useBackendEvent } from "@/lib/hooks";
import { useCaptureSubmit } from "./hooks";

const MODES: CaptureMode[] = ["note", "agent", "workout"];
const HIDE_AFTER_MS = 900;
const MAX_REPOS = 6;

const MODE_INFO: Record<CaptureMode, { label: string; icon: LucideIcon; placeholder: string }> = {
  note: { label: "Note", icon: NotebookPen, placeholder: "Add to today's note · # for a page · > agent · ! set" },
  agent: { label: "Agent", icon: Bot, placeholder: "Describe a task for an agent" },
  workout: { label: "Set", icon: Dumbbell, placeholder: "bench 80x8 · dips +10 x 8 · bw x 12" },
};

function cycle(mode: CaptureMode, step: 1 | -1): CaptureMode {
  return MODES[(MODES.indexOf(mode) + step + MODES.length) % MODES.length];
}

function wrap(i: number, n: number): number {
  return n === 0 ? 0 : (i + n) % n;
}

function Row({ active, onPick, children }: { active: boolean; onPick: () => void; children: React.ReactNode }) {
  return (
    <button
      onMouseDown={(e) => e.preventDefault()}
      onClick={onPick}
      className={cn(
        "flex w-full items-center gap-2 rounded-md px-2.5 py-1.5 text-left text-[13px]",
        active ? "bg-accent text-foreground" : "text-muted-foreground hover:bg-accent/60",
      )}
    >
      {children}
    </button>
  );
}

/** `capture.html`: one line, three modes, Enter to file it. */
export function CaptureView() {
  const rootRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const [text, setText] = useState("");
  const [forced, setForced] = useState<CaptureMode | null>(null);
  const [repos, setRepos] = useState<RepoChoice[]>([]);
  const [repoIdx, setRepoIdx] = useState(0);
  const [choices, setChoices] = useState<Candidate[] | null>(null);
  const [choiceIdx, setChoiceIdx] = useState(0);
  const [error, setError] = useState<string | null>(null);
  const [done, setDone] = useState<string | null>(null);
  const { submit: send, busy, restart } = useCaptureSubmit();
  // One number per time the window is shown, so a late repo list from an
  // earlier showing is dropped instead of landing here.
  const session = useRef(0);
  const hideTimer = useRef<number | null>(null);

  const mode = forced ?? typedMode(text);
  const info = MODE_INFO[mode];

  const loadRepos = () => {
    const s = session.current;
    return ambientApi
      .captureRepos()
      .then((r) => s === session.current && setRepos(r))
      .catch((e) => s === session.current && setError(errorMessage(e)));
  };

  const reset = () => {
    session.current += 1;
    restart();
    if (hideTimer.current !== null) window.clearTimeout(hideTimer.current);
    hideTimer.current = null;
    setText("");
    setForced(null);
    setRepoIdx(0);
    setChoices(null);
    setChoiceIdx(0);
    setError(null);
    setDone(null);
  };

  useEffect(() => {
    void loadRepos();
    inputRef.current?.focus();
  }, []);

  useBackendEvent(events.ambientCaptureShown, () => {
    reset();
    void loadRepos();
    window.setTimeout(() => inputRef.current?.focus(), 0);
  });

  // Fit the window to the content so no transparent margin catches clicks.
  useLayoutEffect(() => {
    const el = rootRef.current;
    if (!el) return;
    const ro = new ResizeObserver(() => {
      void ambientApi.captureResize(Math.ceil(el.getBoundingClientRect().height)).catch(() => undefined);
    });
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  const hide = () => void ambientApi.captureHide();

  const submit = async (exerciseKey?: string) => {
    if (busy || !text.trim()) return;
    setError(null);
    try {
      const repo = mode === "agent" ? repos[repoIdx] : undefined;
      const r = await send({ text, mode: forced, repoId: repo?.id ?? null, exerciseKey: exerciseKey ?? null });
      if (!r) return; // the window was shown again meanwhile
      if (r.status === "choose") {
        setChoices(r.choices);
        setChoiceIdx(0);
        return;
      }
      setChoices(null);
      setDone(r.message);
      hideTimer.current = window.setTimeout(hide, HIDE_AFTER_MS);
    } catch (e) {
      setError(errorMessage(e));
    }
  };

  const onKey = (e: KeyboardEvent<HTMLInputElement>) => {
    const list = choices ?? (mode === "agent" ? repos.slice(0, MAX_REPOS) : []);
    switch (e.key) {
      case "Tab":
        e.preventDefault();
        setForced(cycle(mode, e.shiftKey ? -1 : 1));
        setChoices(null);
        break;
      case "ArrowDown":
      case "ArrowUp": {
        if (list.length === 0) return;
        e.preventDefault();
        const step = e.key === "ArrowDown" ? 1 : -1;
        if (choices) setChoiceIdx((i) => wrap(i + step, list.length));
        else setRepoIdx((i) => wrap(i + step, list.length));
        break;
      }
      case "Enter":
        e.preventDefault();
        void submit(choices ? choices[choiceIdx]?.key : undefined);
        break;
      case "Escape":
        e.preventDefault();
        if (choices) setChoices(null);
        else hide();
        break;
    }
  };

  const Icon = done ? Check : info.icon;
  const shownRepos = repos.slice(0, MAX_REPOS);

  return (
    <div ref={rootRef} className="overflow-hidden rounded-xl border bg-popover text-popover-foreground">
      <div className="flex h-16 items-center gap-3 px-4">
        <span
          className={cn(
            "flex shrink-0 items-center gap-1.5 rounded-md border px-2 py-1 text-[11.5px]",
            done ? "border-done/40 text-done" : "text-muted-foreground",
          )}
        >
          <Icon className="size-3.5" />
          {done ? "Done" : info.label}
        </span>
        {done ? (
          <span className="min-w-0 flex-1 truncate text-[15px]">{done}</span>
        ) : (
          <input
            ref={inputRef}
            value={text}
            onChange={(e) => {
              setText(e.target.value);
              setError(null);
              setChoices(null);
            }}
            onKeyDown={onKey}
            disabled={busy}
            spellCheck={false}
            autoFocus
            placeholder={info.placeholder}
            className="min-w-0 flex-1 bg-transparent text-[15px] outline-none placeholder:text-muted-foreground/70"
          />
        )}
        {!done && <CornerDownLeft className="size-4 shrink-0 text-muted-foreground/60" />}
      </div>

      {!done && choices && (
        <div className="border-t px-2 py-2">
          <div className="micro-label px-2.5 pb-1">Which exercise?</div>
          {choices.map((c, i) => (
            <Row key={c.key} active={i === choiceIdx} onPick={() => void submit(c.key)}>
              <span className="min-w-0 flex-1 truncate">{c.name}</span>
              <span className="font-mono text-[11.5px] tabular text-muted-foreground">
                {c.nextIndex === null ? "all logged" : `set ${c.nextIndex + 1}/${c.sets}`}
              </span>
            </Row>
          ))}
        </div>
      )}

      {!done && !choices && mode === "agent" && (
        <div className="border-t px-2 py-2">
          <div className="micro-label px-2.5 pb-1">Repository · ↑↓ to pick</div>
          {shownRepos.length === 0 ? (
            <div className="px-2.5 py-1.5 text-[13px] text-muted-foreground">Add a repository in Settings first.</div>
          ) : (
            shownRepos.map((r, i) => (
              <Row key={r.id} active={i === repoIdx} onPick={() => setRepoIdx(i)}>
                <span className="min-w-0 flex-1 truncate font-mono text-[12.5px]">{r.name}</span>
              </Row>
            ))
          )}
        </div>
      )}

      {!done && error && <div className="border-t px-4 py-2.5 text-[12.5px] text-failed">{error}</div>}
    </div>
  );
}
