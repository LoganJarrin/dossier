import { useEffect, useMemo, type ReactNode } from "react";
import { useNavigate } from "react-router";
import { Bot, CalendarDays, Dumbbell, GraduationCap, Loader2, Mail, MessageSquare, Newspaper, NotebookPen, type LucideIcon } from "lucide-react";
import { CommandGroup, CommandItem } from "@/components/ui/command";
import type { PaletteSearchProps } from "@/app/types";
import { openMessage } from "@/modules/integrations/mail/reader/openMessage";
import { targetFromSearchItem } from "@/modules/integrations/mail/reader/target";
import { useHomeSearch, type SearchItem } from "./api";
import { openExternal } from "@/lib/open";
import { useDebounced } from "@/lib/hooks";

const DEBOUNCE_MS = 120;
const HL_START = "\u0002";
const HL_END = "\u0003";

const ICONS: Record<string, LucideIcon> = {
  note: NotebookPen,
  thread: Bot,
  comment: MessageSquare,
  event: CalendarDays,
  mail: Mail,
  news: Newspaper,
  exercise: Dumbbell,
  course: GraduationCap,
  assessment: GraduationCap,
  sat_error: GraduationCap,
};

/** Split U+0002 … U+0003 markers into <mark>s. Text is never parsed as HTML. */
export function Highlighted({ text }: { text: string }) {
  const parts: ReactNode[] = [];
  let buf = "";
  let marked = false;
  const flush = () => {
    if (!buf) return;
    parts.push(
      marked ? (
        <mark key={parts.length} className="rounded-sm bg-brand/15 text-foreground">
          {buf}
        </mark>
      ) : (
        buf
      ),
    );
    buf = "";
  };
  for (const ch of text) {
    if (ch === HL_START || ch === HL_END) {
      flush();
      marked = ch === HL_START;
    } else {
      buf += ch;
    }
  }
  flush();
  return <>{parts}</>;
}

function fmtDate(d: string | null): string {
  if (!d) return "";
  const date = d.length === 10 ? new Date(`${d}T00:00:00`) : new Date(d);
  if (Number.isNaN(date.getTime())) return "";
  const sameYear = date.getFullYear() === new Date().getFullYear();
  return date.toLocaleDateString(undefined, { month: "short", day: "numeric", ...(sameYear ? {} : { year: "numeric" }) });
}

const valueOf = (g: number, i: number) => `search:${g}:${i}`;

/**
 * ⌘K results across modules, rendered below "Go to" while typing. Enter opens
 * the item in the app (mail in Dossier's reader sheet, over the current
 * page); ⌘Enter opens news and events in the background and keeps the
 * palette open. Mail never opens in the browser: ⌘Enter on it acts like Enter.
 */
export function PaletteSearch({ query, go, close, backgroundRef }: PaletteSearchProps) {
  const navigate = useNavigate();
  const debounced = useDebounced(query.trim(), DEBOUNCE_MS);
  const results = useHomeSearch(debounced);
  const groups = useMemo(() => (debounced ? (results.data?.groups ?? []) : []), [debounced, results.data]);

  const byValue = useMemo(() => {
    const m = new Map<string, SearchItem>();
    groups.forEach((g, gi) => g.items.forEach((it, ii) => m.set(valueOf(gi, ii), it)));
    return m;
  }, [groups]);

  useEffect(() => {
    backgroundRef.current = (value: string) => {
      const it = byValue.get(value);
      // Mail is left to the normal Enter, which opens the reader.
      if (!it || it.kind === "mail") return false;
      if (it.href) openExternal(it.href);
      else navigate(it.route);
      return true;
    };
    return () => {
      backgroundRef.current = null;
    };
  }, [backgroundRef, byValue, navigate]);

  const select = (it: SearchItem) => {
    const mail = targetFromSearchItem(it);
    if (!mail) return go(it.route);
    close();
    // After the palette's own close, so the sheet keeps focus.
    setTimeout(() => openMessage(mail), 0);
  };

  if (!query.trim()) return null;
  if (groups.length === 0) {
    const pending = results.isFetching || debounced !== query.trim();
    return pending ? (
      <div className="flex items-center gap-2 px-3 py-2 text-[12px] text-muted-foreground">
        <Loader2 className="size-3.5 animate-spin" /> Searching…
      </div>
    ) : results.isError ? (
      <p className="px-3 py-2 text-[12px] text-muted-foreground">Search failed. Try again in a moment.</p>
    ) : null;
  }

  return (
    <>
      {groups.map((g, gi) => (
        <CommandGroup key={g.key} heading={g.label}>
          {g.items.map((it, ii) => {
            const Icon = ICONS[it.kind] ?? NotebookPen;
            return (
              <CommandItem key={`${it.kind}:${it.id}`} value={valueOf(gi, ii)} onSelect={() => select(it)}>
                <Icon className="size-4 shrink-0 text-muted-foreground" />
                <span className="flex min-w-0 flex-1 flex-col">
                  <span className="flex min-w-0 items-baseline gap-2">
                    <span className="truncate">{it.title}</span>
                    {it.subtitle && <span className="truncate text-[11.5px] text-muted-foreground">{it.subtitle}</span>}
                  </span>
                  {it.snippet && (
                    <span className="truncate text-[11.5px] text-muted-foreground">
                      <Highlighted text={it.snippet} />
                    </span>
                  )}
                </span>
                {it.date && (
                  <span className="ml-2 shrink-0 text-[11px] text-muted-foreground tabular">{fmtDate(it.date)}</span>
                )}
              </CommandItem>
            );
          })}
        </CommandGroup>
      ))}
    </>
  );
}
