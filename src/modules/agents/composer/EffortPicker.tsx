import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { cn } from "@/lib/utils";
import { EFFORTS, type EffortChoice } from "../api";

interface Props {
  value: EffortChoice;
  onChange: (v: EffortChoice) => void;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  className?: string;
}

/** Reasoning effort next to the model picker (⌘⇧E opens it); applies from the next run. */
export function EffortPicker({ value, onChange, open, onOpenChange, className }: Props) {
  return (
    <Select value={value} onValueChange={(v) => onChange(v as EffortChoice)} open={open} onOpenChange={onOpenChange}>
      <SelectTrigger size="sm" className={cn("text-[11px]", className)} aria-label="Reasoning effort" title="Reasoning effort (⌘⇧E)"><SelectValue /></SelectTrigger>
      <SelectContent>{EFFORTS.map((e) => <SelectItem key={e.id} value={e.id}>{e.label}</SelectItem>)}</SelectContent>
    </Select>
  );
}
