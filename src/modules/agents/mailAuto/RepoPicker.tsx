import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import type { Repo } from "../api";

const NONE = "__none__";

/** A registered repository, or none. */
export function RepoPicker({
  repos,
  value,
  onChange,
  allowNone,
}: {
  repos: Repo[];
  value: number | null;
  onChange: (id: number | null) => void;
  allowNone?: boolean;
}) {
  // An empty value shows the placeholder.
  const current = value === null ? (allowNone ? NONE : "") : String(value);
  return (
    <Select value={current} onValueChange={(v) => onChange(v === NONE || v === "" ? null : Number(v))}>
      <SelectTrigger size="sm" className="h-7 w-44 text-[12px]">
        <SelectValue placeholder="Pick a repository" />
      </SelectTrigger>
      <SelectContent>
        {allowNone && <SelectItem value={NONE}>No repository</SelectItem>}
        {repos.map((r) => (
          <SelectItem key={r.id} value={String(r.id)}>
            {r.name}
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  );
}
