import { create } from "zustand";
import { Eye } from "lucide-react";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { readChoice, writeChoice } from "@/lib/stored";
import { TOOL_VISIBILITIES, type ToolVisibility } from "./rows";

const KEY = "dossier.agents.toolVisibility";

const LABELS: Record<ToolVisibility, string> = { all: "All", hideSuccessful: "Hide successful", zen: "Zen" };
const HINTS: Record<ToolVisibility, string> = {
  all: "Every tool call",
  hideSuccessful: "Calls only while running or when they fail",
  zen: "Only messages, errors and the result",
};

/** Tool-call visibility in transcripts, kept per device. */
export const useToolVisibility = create<{ mode: ToolVisibility; setMode: (m: ToolVisibility) => void }>((set) => ({
  mode: readChoice(KEY, TOOL_VISIBILITIES, "all"),
  setMode: (mode) => {
    writeChoice(KEY, mode);
    set({ mode });
  },
}));

/** The thread header's All / Hide successful / Zen picker. */
export function VisibilityControl() {
  const { mode, setMode } = useToolVisibility();
  return (
    <Select value={mode} onValueChange={(v) => setMode(v as ToolVisibility)}>
      <SelectTrigger size="sm" className="h-7 gap-1.5 text-[12px]" aria-label="Tool calls" title="Tool calls in the transcript">
        <Eye className="size-3.5 text-muted-foreground" />
        <SelectValue />
      </SelectTrigger>
      <SelectContent>
        {TOOL_VISIBILITIES.map((m) => (
          <SelectItem key={m} value={m} title={HINTS[m]}>{LABELS[m]}</SelectItem>
        ))}
      </SelectContent>
    </Select>
  );
}
