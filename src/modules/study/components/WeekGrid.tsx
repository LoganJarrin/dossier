import { useStudyWeek, type Cell } from "../api";
import { formatRange, weekdayShort } from "../lib/dates";
import { Table } from "./ui";
import { Empty } from "@/components/dossier/kit";

/** The actual week: the morning block, every class from the school calendar, then the evening plan. */
export function WeekGrid({ monday }: { monday: string }) {
  const { data } = useStudyWeek(monday);
  if (!data) return <Empty>Loading the week…</Empty>;
  const anySchool = data.days.some((d) => d.school);

  return (
    <>
      <Table head={["", ...data.days.map((d) => `${weekdayShort(d.date)} ${Number(d.date.slice(8))}`)]}>
        {data.morningTime !== null && (
          <tr>
            <td className="micro-label">{data.morningTime}</td>
            {data.days.map((d) => (
              <td key={d.date}>{d.morning ?? ""}</td>
            ))}
          </tr>
        )}
        {data.slots.map(([slot, label], i) => (
          <tr key={slot}>
            <td className="micro-label whitespace-nowrap">{label}</td>
            {data.days.map((d) => (
              <td key={d.date}>
                {d.school ? (
                  <CellView cell={d.cells[i]} />
                ) : i === 0 ? (
                  <span className="text-muted-foreground">{anySchool ? "No school" : ""}</span>
                ) : null}
              </td>
            ))}
          </tr>
        ))}
        {data.hasOther && (
          <tr>
            <td className="micro-label">Other</td>
            {data.days.map((d) => (
              <td key={d.date}>
                {d.other.map((e) => (
                  <div key={e.s + e.t}>
                    {e.t} <span className="tabular text-muted-foreground">{formatRange(e.s, e.e)}</span>
                  </div>
                ))}
              </td>
            ))}
          </tr>
        )}
        {data.evening.map((row) => (
          <tr key={row.time}>
            <td className="micro-label whitespace-nowrap">{row.time}</td>
            {row.cells.length === 1 ? (
              <td colSpan={data.days.length}>{row.cells[0]}</td>
            ) : (
              row.cells.map((label, i) => <td key={data.days[i]?.date ?? i}>{label}</td>)
            )}
          </tr>
        ))}
      </Table>
      <Table>
        {data.weekend.map((row) => (
          <tr key={row.time}>
            <td className="micro-label w-[60px]">{row.time}</td>
            <td>{row.cells[0] ?? ""}</td>
          </tr>
        ))}
      </Table>
      {!anySchool && (
        <Empty>No classes this week. Connect your school calendar in Settings to fill the period grid.</Empty>
      )}
    </>
  );
}

function CellView({ cell }: { cell: Cell }) {
  if (cell.type === "empty") return null;
  if (cell.type === "free") return <span className="text-muted-foreground">Free period</span>;
  return (
    <>
      <div className={cell.free ? "text-muted-foreground" : undefined}>{cell.title}</div>
      <div className="tabular text-[11.5px] text-muted-foreground">
        {formatRange(cell.start, cell.end)}
        {cell.room !== "" && ` · ${cell.room}`}
      </div>
    </>
  );
}
