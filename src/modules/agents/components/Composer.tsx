import { useMemo, useRef, useState, type KeyboardEvent, type Ref } from "react";
import { Link, useNavigate } from "react-router";
import { ArrowUp, GitBranch, Loader2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { Textarea } from "@/components/ui/textarea";
import { toast } from "sonner";
import { SETTING_KEYS } from "@/lib/bindings";
import { useSetting } from "@/lib/settings";
import { cn } from "@/lib/utils";
import { MODELS, normaliseModel, PERMISSION_MODES, type EffortChoice, type Model, type PermissionMode } from "../api";
import { isActive } from "../format";
import { useRepos, useRoutePreview, useStartThread, useThreads, useWorktrees } from "../hooks";
import { RepoAvatar, StatusIcon } from "./StatusDot";
import { draftKey, useDraft } from "../composer/drafts";
import { composerAction, cycle, keyOf, sendHint } from "../composer/keys";
import { useDefaultPermissionMode, useSendKey } from "../composer/settings";
import { EffortPicker } from "../composer/EffortPicker";
import { BasePicker } from "../composer/BasePicker";
import { ATTACHMENTS_ONLY_PROMPT } from "../composer/attachments";
import { AttachButton, AttachmentChips } from "../composer/AttachmentChips";
import { useAttachments } from "../composer/useAttachments";
import { timeAgo } from "@/lib/format";

const NEW_WORKTREE = "__new__";
const MODE_IDS = PERMISSION_MODES.map((m) => m.id);

/** Home composer on the hero seam: "What should your agents work on?" */
export function Composer({ inputRef }: { inputRef?: Ref<HTMLTextAreaElement> }) {
  const navigate = useNavigate();
  const repos = useRepos();
  const worktrees = useWorktrees();
  const threads = useThreads();
  const start = useStartThread();
  const globalModel = useSetting<unknown>(SETTING_KEYS.agentsDefaultModel, "auto");
  const repoModels = useSetting<Record<string, unknown>>(SETTING_KEYS.agentsRepoModels, {});
  const [tab, setTab] = useState<"new" | "running">("new");
  const { text: prompt, setDraft: setPrompt } = useDraft(draftKey(null));
  const [repoId, setRepoId] = useState<string>("");
  const [worktree, setWorktree] = useState<string>(NEW_WORKTREE);
  const [model, setModel] = useState<Model | "">("");
  const [mode, setMode] = useState<PermissionMode | "">("");
  const defaultMode = useDefaultPermissionMode();
  const sendKey = useSendKey();
  const [modelOpen, setModelOpen] = useState(false);
  const [effort, setEffort] = useState<EffortChoice>("default");
  const [effortOpen, setEffortOpen] = useState(false);
  const [base, setBase] = useState<string | null>(null);
  const [baseOpen, setBaseOpen] = useState(false);
  const atts = useAttachments();
  const promptNow = useRef(prompt);
  promptNow.current = prompt;

  const enabledRepos = useMemo(() => (repos.data ?? []).filter((r) => r.enabled), [repos.data]);
  const effectiveRepo = repoId || (enabledRepos[0] ? String(enabledRepos[0].id) : "");
  const repoWorktrees = useMemo(
    () => (worktrees.data ?? []).filter((w) => String(w.repoId) === effectiveRepo && !w.isMain),
    [worktrees.data, effectiveRepo],
  );
  const repoRow = enabledRepos.find((r) => String(r.id) === effectiveRepo);
  const repoDefault = repoModels[effectiveRepo];
  const defaultModel = normaliseModel(repoDefault ?? globalModel);
  const chosenModel: Model = model || defaultModel;
  const chosenMode: PermissionMode = mode || defaultMode;
  const preview = useRoutePreview(chosenModel, prompt);
  const running = useMemo(() => (threads.data ?? []).filter((t) => isActive(t.state)), [threads.data]);
  const canSubmit = (prompt.trim().length > 0 || atts.items.length > 0) && effectiveRepo !== "" && !start.isPending;

  // In the background the box is cleared at once for the next task, and the prompt comes back if the start fails.
  const submit = (background = false) => {
    if (!canSubmit) return;
    const typed = prompt.trim();
    const sent = typed || ATTACHMENTS_ONLY_PROMPT;
    const attachments = atts.payload();
    if (background) {
      setPrompt("");
      setModel("");
      setMode("");
      setEffort("default");
      setBase(null);
    }
    // Draft, toast and restore hang off the promise: mutate-level callbacks are dropped once Home unmounts, and a new worktree can take seconds.
    start
      .mutateAsync(
        {
          repoId: Number(effectiveRepo),
          prompt: sent,
          model: chosenModel,
          permissionMode: chosenMode,
          worktreePath: worktree === NEW_WORKTREE ? null : worktree,
          baseRef: worktree === NEW_WORKTREE ? base : null,
          effort: effort === "default" ? null : effort,
          attachments,
        },
        { onSuccess: (t) => { if (!background) navigate(`/agents/${t.id}`); } },
      )
      .then(
        (t) => {
          atts.clear();
          if (background) toast.success("Started in the background", { description: t.title, action: { label: "Open", onClick: () => navigate(`/agents/${t.id}`) } });
          else setPrompt("");
        },
        () => {
          if (background && !promptNow.current) setPrompt(typed);
        },
      );
  };
  const onKey = (e: KeyboardEvent<HTMLElement>) => {
    const action = composerAction(keyOf(e), sendKey);
    if (action === "branch") {
      e.preventDefault();
      if (worktree === NEW_WORKTREE) setBaseOpen(true);
      return;
    }
    if (action === "model" || action === "mode" || action === "effort") {
      e.preventDefault();
      if (action === "model") setModelOpen(true);
      else if (action === "effort") setEffortOpen(true);
      else setMode(cycle(MODE_IDS, chosenMode));
      return;
    }
    if ((action === "send" || action === "queue" || action === "background") && e.target instanceof HTMLTextAreaElement) {
      e.preventDefault();
      submit(action === "background");
    }
  };

  return (
    <div className="rounded-xl border bg-card shadow-[0_8px_30px_rgba(0,0,0,0.18)]">
      <div className="flex items-center gap-1 border-b px-2 pt-1">
        {(["new", "running"] as const).map((t) => (
          <button
            key={t}
            onClick={() => setTab(t)}
            className={cn(
              "-mb-px border-b-2 border-transparent px-2.5 py-1.5 text-[12.5px] text-muted-foreground",
              tab === t && "border-foreground text-foreground",
            )}
          >
            {t === "new" ? "New task" : `Running agents ${running.length}`}
          </button>
        ))}
      </div>
      {tab === "new" ? (
        <div className={cn("rounded-b-xl p-2.5", atts.dragging && "outline-dashed outline-1 outline-foreground/50")} onKeyDown={onKey} {...atts.dropProps}>
          <AttachmentChips items={atts.items} onRemove={atts.remove} />
          <Textarea
            ref={inputRef}
            value={prompt}
            onChange={(e) => setPrompt(e.target.value)}
            onPaste={atts.onPaste}
            placeholder="Describe a task, a bug to fix, an idea to try…"
            className="min-h-[76px] resize-none border-0 bg-transparent px-1.5 text-[13.5px] shadow-none focus-visible:ring-0"
          />
          <div className="mt-1.5 flex flex-wrap items-center gap-1.5">
            <AttachButton onFiles={(f) => void atts.add(f)} className="size-7" />
            <Select value={effectiveRepo} onValueChange={(v) => { setRepoId(v); setWorktree(NEW_WORKTREE); setBase(null); }}>
              <SelectTrigger size="sm" className="h-7 gap-1.5 text-[12px]">
                <SelectValue placeholder="Repository" />
              </SelectTrigger>
              <SelectContent>
                {enabledRepos.map((r) => (
                  <SelectItem key={r.id} value={String(r.id)}>
                    <span className="flex items-center gap-2"><RepoAvatar name={r.name} size={12} />{r.name}</span>
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
            <Select value={worktree} onValueChange={setWorktree}>
              <SelectTrigger size="sm" className="h-7 gap-1.5 text-[12px]">
                <GitBranch className="size-3 text-muted-foreground" />
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={NEW_WORKTREE}>New worktree</SelectItem>
                {repoWorktrees.map((w) => (
                  <SelectItem key={w.path} value={w.path}>
                    <span className="font-mono text-[12px]">{w.branch ?? w.path}</span>
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
            {worktree === NEW_WORKTREE && repoRow && (
              <BasePicker repoId={repoRow.id} defaultBranch={repoRow.defaultBranch} value={base} onChange={setBase} open={baseOpen} onOpenChange={setBaseOpen} />
            )}
            <Select value={chosenModel} onValueChange={(v) => setModel(v as Model)} open={modelOpen} onOpenChange={setModelOpen}>
              <SelectTrigger size="sm" className="h-7 text-[12px]" aria-label="Model" title="Model (⌘⇧M)"><SelectValue /></SelectTrigger>
              <SelectContent>
                {MODELS.map((m) => <SelectItem key={m.id} value={m.id}>{m.label}</SelectItem>)}
              </SelectContent>
            </Select>
            <EffortPicker value={effort} onChange={setEffort} open={effortOpen} onOpenChange={setEffortOpen} className="h-7 text-[12px]" />
            <Select value={chosenMode} onValueChange={(v) => setMode(v as PermissionMode)}>
              <SelectTrigger size="sm" className="h-7 text-[12px]" aria-label="Permission mode" title="Permission mode (⌘⇧A cycles)"><SelectValue /></SelectTrigger>
              <SelectContent>
                {PERMISSION_MODES.map((m) => <SelectItem key={m.id} value={m.id}>{m.label}</SelectItem>)}
              </SelectContent>
            </Select>
            {prompt.trim() && preview.data && (
              <span className="truncate text-[11.5px] text-muted-foreground" title="Auto routes hard diagnosis and analysis to Fable and everything else to Opus.">
                {preview.data.summary}
              </span>
            )}
            <Button size="sm" variant="ghost" className="ml-auto h-7 px-2 text-[11.5px] text-muted-foreground" onClick={() => submit(true)} disabled={!canSubmit} title="Start without opening the thread (⌥⌘↵)">
              Start in background
            </Button>
            <span className="text-[11px] text-faint">{sendHint(sendKey)}</span>
            <Button size="icon-sm" onClick={() => submit()} disabled={!canSubmit} aria-label="Start task" title={`Start task (${sendHint(sendKey)})`}>
              {start.isPending ? <Loader2 className="animate-spin" /> : <ArrowUp />}
            </Button>
          </div>
          {enabledRepos.length === 0 && repos.isSuccess && (
            <p className="px-1.5 pt-2 text-[12px] text-muted-foreground">
              No repositories yet. Add one under Settings → Repositories & agents.
            </p>
          )}
        </div>
      ) : (
        <ul className="divide-y">
          {running.length === 0 && <li className="px-3.5 py-4 text-[12.5px] text-muted-foreground">Nothing is running right now.</li>}
          {running.map((t) => (
            <li key={t.id}>
              <Link to={`/agents/${t.id}`} className="flex items-center gap-2.5 px-3.5 py-2 text-[12.5px] hover:bg-accent/60">
                <StatusIcon state={t.state} />
                <span className="truncate">{t.title}</span>
                <span className="ml-auto flex items-center gap-1.5 font-mono text-[11px] text-muted-foreground">
                  <RepoAvatar name={t.repoName} size={10} />{t.repoName} · {timeAgo(t.updatedAt)}
                </span>
              </Link>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
