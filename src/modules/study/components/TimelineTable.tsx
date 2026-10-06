import { useState } from "react";
import { Pencil, Plus } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { api, useStudyMutation, type TimelineRow } from "../api";
import { relDays } from "../lib/dates";
import { DeleteButton, Table } from "./ui";
import { Empty } from "@/components/dossier/kit";

/**
 * A plan timeline (SAT calendar, applications, build windows). Read-only by
 * default; the pencil turns it into an editor so the plan can change without code.
 */
export function TimelineTable({ rows, list }: { rows: TimelineRow[]; list: TimelineRow["list"] }) {
  const [editing, setEditing] = useState(false);
  const dated = list !== "build";

  return (
    <div className="relative">
      <button
        type="button"
        onClick={() => setEditing((e) => !e)}
        className="absolute -top-8 right-0 grid size-6 place-items-center rounded text-faint hover:bg-muted hover:text-foreground"
        title={editing ? "Done editing" : "Edit this timeline"}
        aria-label={editing ? "Done editing" : "Edit this timeline"}
      >
        <Pencil className="size-3.5" />
      </button>
      {editing ? (
        <Editor rows={rows} list={list} dated={dated} />
      ) : rows.length === 0 ? (
        <Empty>Nothing on this timeline yet.</Empty>
      ) : (
        <Table>
          {rows.map((r) => (
            <tr key={r.id}>
              <td className="micro-label w-[120px] whitespace-nowrap">{r.whenLabel}</td>
              <td>{r.what}</td>
              {dated && (
                <td className="w-[80px] text-right tabular text-[12px] text-muted-foreground">
                  {r.inDays === null ? "" : relDays(r.inDays)}
                </td>
              )}
            </tr>
          ))}
        </Table>
      )}
    </div>
  );
}

function Editor({ rows, list, dated }: { rows: TimelineRow[]; list: TimelineRow["list"]; dated: boolean }) {
  const save = useStudyMutation(api.timelineSave);
  const remove = useStudyMutation(api.timelineDelete);
  const nextOrd = rows.reduce((m, r) => Math.max(m, r.ord + 1), 0);

  return (
    <div className="space-y-1.5">
      {rows.map((r) => (
        <EditRow key={r.id} row={r} dated={dated} onSave={(row) => save.mutate(row)} onDelete={() => remove.mutate(r.id)} />
      ))}
      <Button
        size="sm"
        variant="ghost"
        onClick={() => save.mutate({ id: 0, list, whenLabel: "New", what: "Describe it", day: "", ord: nextOrd })}
      >
        <Plus /> Add row
      </Button>
    </div>
  );
}

function EditRow({
  row,
  dated,
  onSave,
  onDelete,
}: {
  row: TimelineRow;
  dated: boolean;
  onSave: (r: Omit<TimelineRow, "inDays">) => void;
  onDelete: () => void;
}) {
  const [draft, setDraft] = useState(row);
  const commit = () => {
    if (draft.whenLabel !== row.whenLabel || draft.what !== row.what || draft.day !== row.day) {
      onSave({ id: row.id, list: row.list, whenLabel: draft.whenLabel, what: draft.what, day: draft.day, ord: row.ord });
    }
  };
  return (
    <div className="flex items-center gap-2">
      <Input
        className="w-[120px]"
        value={draft.whenLabel}
        aria-label="When"
        onChange={(e) => setDraft({ ...draft, whenLabel: e.target.value })}
        onBlur={commit}
      />
      <Input value={draft.what} aria-label="What" onChange={(e) => setDraft({ ...draft, what: e.target.value })} onBlur={commit} />
      {dated && (
        <Input
          type="date"
          className="w-[150px]"
          value={draft.day}
          aria-label="Date"
          onChange={(e) => setDraft({ ...draft, day: e.target.value })}
          onBlur={commit}
        />
      )}
      <DeleteButton title="Remove row" onClick={onDelete} />
    </div>
  );
}
