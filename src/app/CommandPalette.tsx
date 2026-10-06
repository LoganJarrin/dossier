import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { useNavigate } from "react-router";
import { create } from "zustand";
import { Command, CommandDialog, CommandEmpty, CommandGroup, CommandInput, CommandItem, CommandList } from "@/components/ui/command";
import { useTheme } from "@/lib/theme";
import { COMMANDS, NAV, PALETTE_SEARCH } from "./registry";

export const usePalette = create<{ open: boolean; setOpen: (o: boolean) => void }>((set) => ({
  open: false,
  setOpen: (open) => set({ open }),
}));

/** Every word of the query appears in the label or keywords. */
function matches(query: string, label: string, keywords: string[] = []): boolean {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  if (words.length === 0) return true;
  const hay = [label, ...keywords].join(" ").toLowerCase();
  return words.every((w) => hay.includes(w));
}

const GO_TO = [
  { to: "/", label: "Home", icon: undefined },
  ...NAV.map((n) => ({ to: n.to, label: n.label, icon: n.icon })),
  { to: "/settings", label: "Settings", icon: undefined },
];
const GROUPS = [...new Set(COMMANDS.map((c) => c.group))];
const THEMES = ["system", "dark", "light"] as const;

export function CommandPalette() {
  const { open, setOpen } = usePalette();
  const navigate = useNavigate();
  const setMode = useTheme((s) => s.setMode);
  const [query, setQuery] = useState("");
  const [selected, setSelected] = useState("");
  const backgroundRef = useRef<((value: string) => boolean) | null>(null);

  useEffect(() => {
    const onKey = (e: globalThis.KeyboardEvent) => {
      if (e.key.toLowerCase() === "k" && (e.metaKey || e.ctrlKey)) {
        e.preventDefault();
        setOpen(!usePalette.getState().open);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [setOpen]);

  useEffect(() => {
    if (!open) {
      setQuery("");
      setSelected(""); // the next search starts at its own first result
    }
  }, [open]);

  const go = (to: string) => {
    setOpen(false);
    navigate(to);
  };

  // ⌘Enter opens a search result in the background; cmdk skips its own
  // Enter handling when the event is default-prevented.
  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key === "Enter" && (e.metaKey || e.ctrlKey) && backgroundRef.current?.(selected)) {
      e.preventDefault();
    }
  };

  const q = query.trim();
  const goTo = GO_TO.filter((n) => matches(q, n.label));
  const commands = GROUPS.map((g) => ({
    group: g,
    items: COMMANDS.filter((c) => c.group === g && matches(q, c.label, c.keywords)),
  })).filter((g) => g.items.length > 0);
  const themes = THEMES.filter((m) => matches(q, `Theme: ${m}`, ["appearance"]));

  return (
    <CommandDialog open={open} onOpenChange={setOpen}>
      <Command shouldFilter={false} value={selected} onValueChange={setSelected} onKeyDown={onKeyDown}>
        <CommandInput placeholder="Go to, run, or search everything…" value={query} onValueChange={setQuery} />
        <CommandList>
          <CommandEmpty>Nothing matches.</CommandEmpty>
          {goTo.length > 0 && (
            <CommandGroup heading="Go to">
              {goTo.map((n) => (
                <CommandItem key={n.to} value={`nav:${n.to}`} onSelect={() => go(n.to)}>
                  {n.icon && <n.icon className="size-4" />} {n.label}
                </CommandItem>
              ))}
            </CommandGroup>
          )}
          {PALETTE_SEARCH && q && <PALETTE_SEARCH query={query} go={go} close={() => setOpen(false)} backgroundRef={backgroundRef} />}
          {commands.map(({ group, items }) => (
            <CommandGroup key={group} heading={group}>
              {items.map((c) => (
                <CommandItem
                  key={c.id}
                  value={`cmd:${c.id}`}
                  onSelect={() => {
                    setOpen(false);
                    c.run({ navigate });
                  }}
                >
                  {c.label}
                </CommandItem>
              ))}
            </CommandGroup>
          ))}
          {themes.length > 0 && (
            <CommandGroup heading="Theme">
              {themes.map((m) => (
                <CommandItem
                  key={m}
                  value={`theme:${m}`}
                  onSelect={() => {
                    setMode(m);
                    setOpen(false);
                  }}
                >
                  Theme: {m}
                </CommandItem>
              ))}
            </CommandGroup>
          )}
        </CommandList>
      </Command>
    </CommandDialog>
  );
}
