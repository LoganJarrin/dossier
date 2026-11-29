import { Check, GitBranch } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Command, CommandEmpty, CommandGroup, CommandInput, CommandItem, CommandList } from "@/components/ui/command";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { cn } from "@/lib/utils";
import { useRepoBranches } from "../lifecycle/hooks";

interface Props {
  repoId: number | null;
  defaultBranch: string;
  /** The picked branch; null is the repo's default branch. */
  value: string | null;
  onChange: (branch: string | null) => void;
  open: boolean;
  onOpenChange: (open: boolean) => void;
}

/**
 * The branch a new worktree starts from (⌘⇧G): the repo's local and remote
 * branches, searchable, the default branch first. Branches load when the
 * picker opens; Rust checks the choice again before making the worktree.
 */
export function BasePicker({ repoId, defaultBranch, value, onChange, open, onOpenChange }: Props) {
  const branches = useRepoBranches(repoId, open);
  const current = value ?? defaultBranch;
  const list = branches.data ?? [];
  const pick = (name: string) => {
    onChange(name === defaultBranch ? null : name);
    onOpenChange(false);
  };
  const group = (remote: boolean) => list.filter((b) => b.remote === remote);
  return (
    <Popover open={open} onOpenChange={onOpenChange}>
      <PopoverTrigger asChild>
        <Button size="sm" variant="outline" className="h-7 max-w-[180px] gap-1.5 px-2 text-[12px] font-normal" title="Base branch for the new worktree (⌘⇧G)" aria-label="Base branch">
          <GitBranch className="size-3 text-muted-foreground" />
          <span className="truncate font-mono text-[11.5px]">from {current}</span>
        </Button>
      </PopoverTrigger>
      <PopoverContent align="start" className="w-72 p-0">
        <Command>
          <CommandInput placeholder="Search branches" />
          <CommandList className="max-h-72">
            <CommandEmpty>{branches.isLoading ? "Loading branches…" : branches.isError ? "Could not list branches." : "No branch matches."}</CommandEmpty>
            {[false, true].map((remote) =>
              group(remote).length === 0 ? null : (
                <CommandGroup key={String(remote)} heading={remote ? "Remote" : "Local"}>
                  {group(remote).map((b) => (
                    <CommandItem key={`${remote}:${b.name}`} value={b.name} onSelect={() => pick(b.name)} className="font-mono text-[12px]">
                      <Check className={cn("size-3", b.name === current ? "opacity-100" : "opacity-0")} />
                      <span className="truncate">{b.name}</span>
                      {b.isDefault && <span className="ml-auto font-sans text-[10.5px] text-muted-foreground">default</span>}
                    </CommandItem>
                  ))}
                </CommandGroup>
              ),
            )}
          </CommandList>
        </Command>
      </PopoverContent>
    </Popover>
  );
}
