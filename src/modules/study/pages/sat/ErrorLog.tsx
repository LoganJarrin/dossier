import { useState, type RefObject } from "react";
import { Check } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { cn } from "@/lib/utils";
import { api, useStudyMutation, type SatView } from "../../api";
import { DeleteButton, FormRow, H2, Hint, Num, selectClass, Table, Tag } from "../../components/ui";
import { Empty } from "@/components/dossier/kit";
import { formatShort } from "../../lib/dates";
import { PatternChart } from "./SatCharts";

const WINDOWS: { label: string; weeks: number | null }[] = [
  { label: "All", weeks: null },
  { label: "2 wk", weeks: 2 },
  { label: "4 wk", weeks: 4 },
  { label: "8 wk", weeks: 8 },
];

/**
 * The load-bearing part: two dropdowns and a button, so a miss costs about three
 * seconds. An optional note and a "resolved" mark are there when they help.
 */
export function ErrorLog({
  data,
  today,
  domainRef,
}: {
  data: SatView;
  today: string;
  domainRef: RefObject<HTMLSelectElement | null>;
}) {
  const [domain, setDomain] = useState(data.domains[0]);
  const [cause, setCause] = useState(data.causes[0]);
  const [note, setNote] = useState("");
  const log = useStudyMutation(api.satLogError);
  const update = useStudyMutation(api.satUpdateError);
  const remove = useStudyMutation(api.satDeleteError);

  const submit = (e: React.FormEvent) => {
    e.preventDefault();
    log.mutate({ day: today, domain, cause, note }, { onSuccess: () => setNote("") });
  };

  return (
    <>
      <H2 aside={`${data.errorCount} logged · press e to log`}>Error log</H2>
      <FormRow onSubmit={submit}>
        <select ref={domainRef} className={selectClass} aria-label="Domain" value={domain} onChange={(e) => setDomain(e.target.value)}>
          {data.domains.map((d) => (
            <option key={d}>{d}</option>
          ))}
        </select>
        <select className={selectClass} aria-label="Cause" value={cause} onChange={(e) => setCause(e.target.value)}>
          {data.causes.map((c) => (
            <option key={c}>{c}</option>
          ))}
        </select>
        <Input className="min-w-[140px] flex-1" placeholder="note (optional)" aria-label="Note" maxLength={280} value={note} onChange={(e) => setNote(e.target.value)} />
        <Button type="submit" size="sm">
          Log miss
        </Button>
      </FormRow>
      {data.errors.length > 0 ? (
        <Table head={["date", "domain", "cause", "note", ""]}>
          {data.errors.map((x) => (
            <tr key={x.id} className={cn(x.resolved && "opacity-55")}>
              <td className="w-[80px]">
                <Num>{formatShort(x.day)}</Num>
              </td>
              <td className="whitespace-nowrap">{x.domain}</td>
              <td>
                <Tag>{x.cause}</Tag>
              </td>
              <td className="text-muted-foreground">{x.note}</td>
              <td className="w-[64px] whitespace-nowrap text-right">
                <button
                  type="button"
                  title={x.resolved ? "Mark not resolved" : "Mark resolved"}
                  aria-label={x.resolved ? "Mark not resolved" : "Mark resolved"}
                  onClick={() => update.mutate({ id: x.id, note: x.note, resolved: !x.resolved })}
                  className={cn("inline-grid size-6 place-items-center rounded hover:bg-muted", x.resolved ? "text-brand" : "text-faint")}
                >
                  <Check className="size-3.5" />
                </button>
                <DeleteButton title="Remove miss" onClick={() => remove.mutate(x.id)} />
              </td>
            </tr>
          ))}
        </Table>
      ) : (
        <Empty>One row per miss. No free text needed: date, domain, cause.</Empty>
      )}
      {data.errorCount > data.errors.length && (
        <Hint>
          Showing the {data.errors.length} most recent of {data.errorCount}.
        </Hint>
      )}
    </>
  );
}

export function PatternView({
  data,
  weeks,
  onWeeks,
}: {
  data: SatView;
  weeks: number | null;
  onWeeks: (w: number | null) => void;
}) {
  return (
    <>
      <H2
        aside={
          <span className="inline-flex rounded-md border p-0.5">
            {WINDOWS.map((w) => (
              <button
                key={w.label}
                type="button"
                onClick={() => onWeeks(w.weeks)}
                className={cn("rounded px-2 py-0.5 text-[11.5px]", weeks === w.weeks ? "bg-accent text-foreground" : "text-muted-foreground")}
              >
                {w.label}
              </button>
            ))}
          </span>
        }
      >
        Pattern view
      </H2>
      {data.patterns.length > 0 ? (
        <>
          <PatternChart patterns={data.patterns} causes={data.causes} />
          <Table head={["domain", "n", ...data.causes]}>
            {data.patterns.map((p) => (
              <tr key={p.domain}>
                <td>
                  <div className="font-medium">{p.domain}</div>
                  <div className="text-[11.5px] text-muted-foreground">mostly {p.dominant}</div>
                </td>
                <td>
                  <Num className="text-muted-foreground">{p.total}</Num>
                </td>
                {data.causes.map((c, i) => (
                  <td key={c}>
                    <Num accent={c === p.dominant} className={c === p.dominant ? undefined : "text-muted-foreground"}>
                      {p.shares[i]}%
                    </Num>
                  </td>
                ))}
              </tr>
            ))}
          </Table>
        </>
      ) : (
        <Empty>{weeks === null ? "Aggregates appear once misses are logged." : `No misses logged in the last ${weeks} weeks.`}</Empty>
      )}
      <Hint>Concept gap and careless need opposite fixes. Study the pattern, not the individual question.</Hint>
    </>
  );
}
