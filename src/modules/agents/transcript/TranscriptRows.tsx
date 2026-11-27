import { memo, useCallback, useMemo, useState } from "react";
import { ChevronRight } from "lucide-react";
import { cn } from "@/lib/utils";
import { plural } from "@/lib/format";
import { errorMessage } from "@/lib/ipc";
import type { Item } from "../api";
import { formatCost } from "../format";
import { inputOf, resultMeta } from "./parse";
import { useItemResult } from "./query";
import { SUBAGENT_TOOLS, subagentCallOf, subagentSteps, type Children, type Row } from "./rows";
import { AssistantText, Highlight } from "./TextBody";
import { PlanCard } from "./PlanCard";

/** "read 3 files, edited 2, ran 1 command" */
export function summarizeTools(names: readonly string[]): string {
  const n = { read: 0, edit: 0, bash: 0, other: 0 };
  for (const name of names) {
    if (["Read", "Glob", "Grep", "LS"].includes(name)) n.read++;
    else if (["Edit", "Write", "MultiEdit", "NotebookEdit"].includes(name)) n.edit++;
    else if (name === "Bash") n.bash++;
    else n.other++;
  }
  const parts = [];
  if (n.read) parts.push(`read ${plural(n.read, "file")}`);
  if (n.edit) parts.push(`edited ${plural(n.edit, "file")}`);
  if (n.bash) parts.push(`ran ${plural(n.bash, "command")}`);
  if (n.other) parts.push(`used ${plural(n.other, "tool")}`);
  return parts.join(", ") || "thinking";
}

function callArg(item: Item): string {
  const i = inputOf(item) ?? {};
  return String(i.file_path ?? i.notebook_path ?? i.command ?? i.pattern ?? i.query ?? i.url ?? i.description ?? "");
}

const hasResult = (item: Item) => item.resultBytes !== null && item.resultBytes !== undefined;

/** The stored output is longer than the head the item came with. */
function headIsPartial(item: Item): boolean {
  if (!hasResult(item)) return false;
  return (item.resultBytes ?? 0) > new TextEncoder().encode(item.resultHead ?? "").length;
}

function ToolOutput({ runId, item, full, onShowFull }: { runId: number; item: Item; full: boolean; onShowFull: (itemId: string) => void }) {
  const q = useItemResult(runId, item.itemId, full);
  const partial = headIsPartial(item);
  let body: string;
  if (!hasResult(item)) body = "…";
  else if (full && q.data !== undefined) body = q.data;
  else if (full && q.isError) body = `${item.resultHead ?? ""}\n\nCould not load the full output: ${errorMessage(q.error)}`;
  else body = item.resultHead ?? "";
  return (
    <>
      <pre className="selectable mt-1 max-h-72 overflow-auto rounded bg-muted/60 p-2 font-mono text-[11px] leading-4 whitespace-pre-wrap">{body}</pre>
      {partial && !full && (
        <button onClick={() => onShowFull(item.itemId)} className="mt-0.5 text-[11px] text-muted-foreground hover:text-foreground">
          Show full output
        </button>
      )}
      {full && q.isFetching && <p className="mt-0.5 text-[11px] text-muted-foreground">Loading…</p>}
    </>
  );
}

const ToolLine = memo(function ToolLine({ runId, item, expanded, full, found, onExpand, onShowFull }: {
  runId: number;
  item: Item;
  expanded: boolean;
  full: boolean;
  /** The find bar's current match: marked, with the query highlighted. */
  found?: string;
  onExpand: (itemId: string) => void;
  onShowFull: (itemId: string) => void;
}) {
  return (
    <li className={cn("py-0.5 text-[12px]", found !== undefined && "-mx-1 rounded bg-yellow-300/15 px-1")}>
      <button onClick={() => onExpand(item.itemId)} className="flex w-full items-center gap-2 text-left">
        <span className={cn("w-16 shrink-0 font-medium", item.isError ? "text-failed" : "text-foreground/80")}><Highlight text={item.toolName ?? "?"} query={found} /></span>
        <span className="truncate font-mono text-[11.5px] text-muted-foreground"><Highlight text={callArg(item)} query={found} /></span>
      </button>
      {expanded && <ToolOutput runId={runId} item={item} full={full} onShowFull={onShowFull} />}
    </li>
  );
});

export interface ToolGroupUi {
  open: boolean;
  /** The one expanded call in the group, as today. */
  expandedId: string | null;
  /** Calls whose full output was asked for. */
  full: ReadonlySet<string>;
}

const isSubagent = (item: Item) => SUBAGENT_TOOLS.includes(item.toolName ?? "");

/** "Fix the flaky test", from the Task/Agent call's input. */
function helperName(item: Item): string {
  const i = inputOf(item) ?? {};
  return String(i.description ?? i.subagent_type ?? "subagent");
}

interface SubagentProps {
  runId: number;
  item: Item;
  subs: Children<Item>;
  expanded: boolean;
  full: ReadonlySet<string>;
  highlight?: FindHighlight;
  onExpand: (itemId: string) => void;
  onShowFull: (itemId: string) => void;
}

/** A Task/Agent call: "Helper: <description> · N steps", opening to the subagent's steps and its report. */
function SubagentLine({ runId, item, subs, expanded, full, highlight, onExpand, onShowFull }: SubagentProps) {
  const steps = subagentSteps(subs, item.itemId);
  const found = highlight?.itemId === item.itemId ? highlight.query : undefined;
  return (
    <li className={cn("py-0.5 text-[12px]", found !== undefined && "-mx-1 rounded bg-yellow-300/15 px-1")}>
      <button onClick={() => onExpand(item.itemId)} className="flex w-full items-center gap-2 text-left">
        <span className={cn("flex w-16 shrink-0 items-center gap-1 font-medium", item.isError ? "text-failed" : "text-foreground/80")}>
          <ChevronRight className={cn("size-3 transition-transform", expanded && "rotate-90")} />Helper
        </span>
        <span className="truncate text-muted-foreground"><Highlight text={helperName(item)} query={found} /> · {plural(steps.length, "step")}</span>
      </button>
      {expanded && (
        <>
          <SubagentSteps runId={runId} steps={steps} subs={subs} full={full} highlight={highlight} onShowFull={onShowFull} />
          {hasResult(item) && <ToolOutput runId={runId} item={item} full={full.has(item.itemId)} onShowFull={onShowFull} />}
        </>
      )}
    </li>
  );
}

/** A subagent's text and tool calls, indented under its call; which step is open is kept while the row is drawn. */
function SubagentSteps({ runId, steps, subs, full, highlight, onShowFull }: {
  runId: number;
  steps: readonly Item[];
  subs: Children<Item>;
  full: ReadonlySet<string>;
  highlight?: FindHighlight;
  onShowFull: (itemId: string) => void;
}) {
  const [open, setOpen] = useState<string | null>(null);
  const toggle = useCallback((id: string) => setOpen((o) => (o === id ? null : id)), []);
  const foundCall = highlight ? subagentCallOf(steps, subs, highlight.itemId) : null;
  if (steps.length === 0) return <p className="ml-4 py-0.5 text-[11.5px] text-muted-foreground">No steps yet.</p>;
  return (
    <ul className="mt-0.5 ml-1.5 border-l pl-2.5">
      {steps.map((s) => {
        if (s.kind === "assistant_text") {
          const q = highlight?.itemId === s.itemId ? highlight.query : undefined;
          return <li key={s.itemId} className="selectable py-0.5 text-[12px] leading-5 whitespace-pre-wrap text-muted-foreground"><Highlight text={s.text ?? ""} query={q} /></li>;
        }
        const expanded = open === s.itemId || foundCall === s.itemId;
        if (isSubagent(s)) {
          return <SubagentLine key={s.itemId} runId={runId} item={s} subs={subs} expanded={expanded} full={full} highlight={highlight} onExpand={toggle} onShowFull={onShowFull} />;
        }
        return (
          <ToolLine
            key={s.itemId}
            runId={runId}
            item={s}
            expanded={expanded || highlight?.itemId === s.itemId}
            full={full.has(s.itemId)}
            found={highlight?.itemId === s.itemId ? highlight.query : undefined}
            onExpand={toggle}
            onShowFull={onShowFull}
          />
        );
      })}
    </ul>
  );
}

interface ToolGroupProps {
  runId: number;
  groupKey: string;
  items: readonly Item[];
  /** Subagent steps under the group's Task/Agent calls. */
  subs: Children<Item>;
  live: boolean;
  ui: ToolGroupUi;
  onToggle: (groupKey: string) => void;
  onExpand: (groupKey: string, itemId: string) => void;
  onShowFull: (itemId: string) => void;
  highlight?: FindHighlight;
}

const ToolGroup = memo(function ToolGroup({ runId, groupKey, items, subs, live, ui, onToggle, onExpand, onShowFull, highlight }: ToolGroupProps) {
  const summary = useMemo(() => summarizeTools(items.map((it) => it.toolName ?? "?")), [items]);
  const working = live && !items.every(hasResult);
  const expand = useCallback((itemId: string) => onExpand(groupKey, itemId), [onExpand, groupKey]);
  // A find match inside keeps the group open while it is the current match, and opens the helper that holds it.
  const open = ui.open || highlight !== undefined;
  const foundCall = highlight ? subagentCallOf(items, subs, highlight.itemId) : null;
  return (
    <div className="my-1.5 rounded-md border bg-card/40">
      <button onClick={() => onToggle(groupKey)} className="flex w-full items-center gap-1.5 px-2.5 py-1.5 text-[12px] text-muted-foreground">
        <ChevronRight className={cn("size-3 transition-transform", open && "rotate-90")} />
        <span className="text-foreground/80">{working ? "Working" : "Worked"}</span>
        <span>· {summary}</span>
      </button>
      {open && (
        <ul className="border-t px-2.5 py-1.5">
          {items.map((it) =>
            isSubagent(it) ? (
              <SubagentLine
                key={it.itemId}
                runId={runId}
                item={it}
                subs={subs}
                expanded={ui.expandedId === it.itemId || foundCall === it.itemId}
                full={ui.full}
                highlight={highlight}
                onExpand={expand}
                onShowFull={onShowFull}
              />
            ) : (
              <ToolLine
                key={it.itemId}
                runId={runId}
                item={it}
                expanded={ui.expandedId === it.itemId}
                full={ui.full.has(it.itemId)}
                found={highlight?.itemId === it.itemId ? highlight.query : undefined}
                onExpand={expand}
                onShowFull={onShowFull}
              />
            ),
          )}
        </ul>
      )}
    </div>
  );
});

/** The find bar's current match, given only to the row that holds it. */
export interface FindHighlight {
  itemId: string;
  query: string;
}

export interface RowViewProps {
  row: Row<Item>;
  runId: number;
  live: boolean;
  /** Only read for tool rows. */
  toolUi: ToolGroupUi;
  onToggle: (groupKey: string) => void;
  onExpand: (groupKey: string, itemId: string) => void;
  onShowFull: (itemId: string) => void;
  onQuote?: (quote: string) => void;
  highlight?: FindHighlight;
  /** Plan rows only: this is the run's newest plan. */
  latestPlan?: boolean;
}

/** One transcript row, drawn as the event list drew it before items. */
export const RowView = memo(function RowView({ row, runId, live, toolUi, onToggle, onExpand, onShowFull, onQuote, highlight, latestPlan = false }: RowViewProps) {
  const it = row.items[0];
  switch (row.type) {
    case "user":
      return (
        <div className="flex justify-end">
          <div className="max-w-[80%] rounded-2xl rounded-br-md bg-primary px-3.5 py-2 text-[13px] whitespace-pre-wrap text-primary-foreground">
            {it.status === "follow_up" && <span className="micro-label mr-1.5 normal-case text-primary-foreground/60">follow-up</span>}
            <Highlight text={it.text ?? ""} query={highlight?.query} />
          </div>
        </div>
      );
    case "text": {
      const onMouseUp = () => {
        const sel = window.getSelection()?.toString().trim();
        if (sel && onQuote) onQuote(sel);
      };
      return <AssistantText text={row.text} query={highlight?.query} onMouseUp={onMouseUp} />;
    }
    case "tools":
      return <ToolGroup runId={runId} groupKey={row.key} items={row.items} subs={row.children} live={live} ui={toolUi} onToggle={onToggle} onExpand={onExpand} onShowFull={onShowFull} highlight={highlight} />;
    case "plan":
      return <PlanCard item={it} runId={runId} latest={latestPlan} />;
    case "note":
      if (it.status === "session_cleared") {
        return (
          <div className="flex items-center gap-3 py-1 text-[11px] text-faint" role="separator">
            <span className="h-px flex-1 bg-border" />
            New session
            <span className="h-px flex-1 bg-border" />
          </div>
        );
      }
      return it.status === "init"
        ? <p className="text-[11.5px] text-faint">{it.text ?? ""}</p>
        : <p className="selectable font-mono text-[11.5px] text-needs">{it.text ?? ""}</p>;
    case "result": {
      const m = resultMeta(it);
      const ok = !it.isError;
      return (
        <p className={cn("text-[11.5px]", ok ? "text-done" : "text-failed")}>
          {ok ? "Finished" : `Ended: ${m.subtype}`} · {formatCost(m.costUsd)} · {m.numTurns ?? "?"} turns
        </p>
      );
    }
  }
});
