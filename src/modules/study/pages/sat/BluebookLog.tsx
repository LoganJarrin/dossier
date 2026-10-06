import { useState } from "react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { api, useStudyMutation, type SatView } from "../../api";
import { Callout, DeleteButton, FormRow, H2, Num, Table } from "../../components/ui";
import { Empty } from "@/components/dossier/kit";
import { formatShort } from "../../lib/dates";
import { BluebookChart } from "./SatCharts";

const MIN = 200;
const MAX = 800;

/** Official tests are calibration only. Six exist; never two inside a fortnight. */
export function BluebookLog({ data, today }: { data: SatView; today: string }) {
  const blank = { day: today, rw: "", math: "", notes: "" };
  const [draft, setDraft] = useState(blank);
  const log = useStudyMutation(api.satLogBluebook);
  const remove = useStudyMutation(api.satDeleteBluebook);
  const toScore = (raw: string) => (raw.trim() === "" ? null : Number(raw));

  const submit = (e: React.FormEvent) => {
    e.preventDefault();
    log.mutate(
      { day: draft.day, rw: toScore(draft.rw), math: toScore(draft.math), notes: draft.notes },
      { onSuccess: () => setDraft(blank) },
    );
  };

  return (
    <>
      <H2 aside="calibration only">Bluebook</H2>
      {data.spacing && (
        <Callout>
          Two official tests sat {data.spacing.gap} days apart ({formatShort(data.spacing.earlier)} →{" "}
          {formatShort(data.spacing.later)}). Tests that close together lose calibration value, so spacing the rest about a
          month apart keeps each one informative.
        </Callout>
      )}
      <FormRow onSubmit={submit}>
        <Input
          type="date"
          required
          className="w-[150px]"
          aria-label="Test date"
          value={draft.day}
          onChange={(e) => setDraft({ ...draft, day: e.target.value })}
        />
        <Input
          type="number"
          min={MIN}
          max={MAX}
          className="w-[90px]"
          placeholder="R&W"
          aria-label="Reading and writing score"
          value={draft.rw}
          onChange={(e) => setDraft({ ...draft, rw: e.target.value })}
        />
        <Input
          type="number"
          min={MIN}
          max={MAX}
          className="w-[90px]"
          placeholder="Math"
          aria-label="Math score"
          value={draft.math}
          onChange={(e) => setDraft({ ...draft, math: e.target.value })}
        />
        <Input
          className="min-w-[120px] flex-1"
          placeholder="notes"
          aria-label="Notes"
          value={draft.notes}
          onChange={(e) => setDraft({ ...draft, notes: e.target.value })}
        />
        <Button type="submit" size="sm">
          Log
        </Button>
      </FormRow>
      {data.bluebook.length > 0 ? (
        <>
          <BluebookChart tests={data.bluebook} />
          <Table head={["date", "R&W", "Math", "Total", "notes", ""]}>
            {data.bluebook.map((t) => (
              <tr key={t.id}>
                <td>
                  <Num>{formatShort(t.day)}</Num>
                </td>
                <td>
                  <Num>{t.rw ?? "—"}</Num>
                </td>
                <td>
                  <Num>{t.math ?? "—"}</Num>
                </td>
                <td>
                  <Num accent>{t.total ?? "—"}</Num>
                </td>
                <td className="text-muted-foreground">{t.notes}</td>
                <td className="w-8 text-right">
                  <DeleteButton title="Remove test" onClick={() => remove.mutate(t.id)} />
                </td>
              </tr>
            ))}
          </Table>
        </>
      ) : (
        <Empty>Six official tests exist. Never two inside a fortnight. January is the first baseline.</Empty>
      )}
    </>
  );
}
