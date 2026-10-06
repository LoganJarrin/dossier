import { useState, type ReactNode } from "react";
import { useNavigate } from "react-router";
import { FileText } from "lucide-react";
import { Command, CommandDialog, CommandEmpty, CommandGroup, CommandInput, CommandItem, CommandList } from "@/components/ui/command";
import { useSearch, useTree } from "../api";
import { useNotesUi } from "../store";
import { displayTitle, recentPages } from "../tree";
import { useDebounced } from "@/lib/hooks";

/** Render an FTS snippet, turning \u0002…\u0003 into <mark> without any HTML. */
export function Snippet({ text }: { text: string }) {
  const parts: ReactNode[] = [];
  text.split("\u0002").forEach((chunk, i) => {
    if (i === 0) {
      parts.push(chunk);
      return;
    }
    const [hit, rest = ""] = chunk.split("\u0003");
    parts.push(
      <mark key={i} className="rounded-sm bg-needs/25 px-px text-foreground">
        {hit}
      </mark>,
      rest,
    );
  });
  return <>{parts}</>;
}

/** Full-text search across every page (SQLite FTS5 on the backend). */
export function SearchDialog() {
  const { searchOpen, setSearchOpen } = useNotesUi();
  const [q, setQ] = useState("");
  const query = useDebounced(q, 150);
  const hits = useSearch(query);
  const tree = useTree();
  const navigate = useNavigate();

  const go = (id: string) => {
    setSearchOpen(false);
    setQ("");
    navigate(`/notes/${id}`);
  };
  const recent = recentPages(tree.data, 6);

  return (
    <CommandDialog
      open={searchOpen}
      onOpenChange={setSearchOpen}
      title="Search notes"
      description="Search the title and text of every page."
      className="sm:max-w-xl"
    >
      <Command shouldFilter={false}>
        <CommandInput value={q} onValueChange={setQ} placeholder="Search notes…" />
        <CommandList className="max-h-[420px]">
          {q.trim() ? (
            <>
              <CommandEmpty>{hits.isFetching ? "Searching…" : "No pages match."}</CommandEmpty>
              {hits.data?.map((h) => (
                <CommandItem key={h.id} value={h.id} onSelect={() => go(h.id)} className="flex-col items-start gap-0.5">
                  <span className="flex items-center gap-2 text-[13px]">
                    {h.icon ?? <FileText className="size-3.5 opacity-70" />}
                    {displayTitle(h)}
                  </span>
                  {h.snippet && (
                    <span className="line-clamp-2 text-[12px] text-muted-foreground">
                      <Snippet text={h.snippet} />
                    </span>
                  )}
                </CommandItem>
              ))}
            </>
          ) : (
            <CommandGroup heading="Recent">
              {recent.map((p) => (
                <CommandItem key={p.id} value={p.id} onSelect={() => go(p.id)}>
                  {p.icon ?? <FileText className="size-3.5 opacity-70" />}
                  {displayTitle(p)}
                </CommandItem>
              ))}
            </CommandGroup>
          )}
        </CommandList>
      </Command>
    </CommandDialog>
  );
}
