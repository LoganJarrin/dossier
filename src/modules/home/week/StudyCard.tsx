import { Link } from "react-router";
import { Bar, Cell, Dot, Hint, Quiet, SectionState, Stat } from "../brief/parts";
import type { Section } from "../api";
import type { StudyWeek, UpcomingTest } from "./api";
import { MissBars, StudyBars } from "./charts";
import { shortDay } from "./dates";

function GroupRows({ groups }: { groups: StudyWeek["groups"] }) {
  return (
    <div className="space-y-1.5">
      {groups.map((g) => (
        <div key={g.group} className="grid grid-cols-[minmax(0,1fr)_3.5rem_6rem] items-center gap-3 text-[12.5px]">
          <span className="truncate">{g.name}</span>
          <span className="text-right text-[11px] text-muted-foreground tabular">
            {g.done}/{g.planned}
          </span>
          <Bar done={g.done} total={g.planned} />
        </div>
      ))}
    </div>
  );
}

export function TestList({ tests, empty }: { tests: UpcomingTest[]; empty: string }) {
  if (tests.length === 0) return <Quiet>{empty}</Quiet>;
  return (
    <div className="space-y-1">
      {tests.map((t) => (
        <p key={`${t.day}-${t.title}-${t.course}`} className="flex items-center gap-2 text-[12.5px]">
          <Dot tone={t.practiced ? "done" : "needs"} />
          <span className="truncate">{t.title}</span>
          {t.course && <span className="truncate text-muted-foreground">{t.course}</span>}
          <span className="ml-auto text-[11px] text-muted-foreground tabular">{shortDay(t.day)}</span>
        </p>
      ))}
    </div>
  );
}

const score = (n: number | null) => (n === null ? "–" : String(n));

function latestTotal(bluebook: StudyWeek["bluebook"]): number | null {
  const last = bluebook[bluebook.length - 1];
  return last && last.rw !== null && last.math !== null ? last.rw + last.math : null;
}

function SatBlock({ s }: { s: StudyWeek }) {
  return (
    <div className="space-y-2">
      <div className="grid grid-cols-3 gap-3">
        <Stat value={s.sat.math + s.sat.rw} label="SAT questions" />
        <Stat value={s.missCount} label="misses logged" tone={s.missCount > 0 ? "needs" : "muted"} />
        <Stat value={score(latestTotal(s.bluebook))} label="Bluebook total" />
      </div>
      <p className="text-[11.5px] text-muted-foreground tabular">
        {s.sat.math} math · {s.sat.rw} reading and writing
      </p>
      {s.bluebook.map((b) => (
        <p key={b.day} className="text-[12px] tabular">
          Bluebook {shortDay(b.day)}: R&amp;W {score(b.rw)} · Math {score(b.math)}
        </p>
      ))}
      <MissBars misses={s.misses} causes={s.causes} />
    </div>
  );
}

function StudyReviewNote({ s }: { s: StudyWeek }) {
  const r = s.review;
  return (
    <div className="space-y-1">
      <div className="flex items-center gap-2">
        <span className="micro-label">Study review · {s.isoWeek}</span>
        <Link to="/study/review" className="ml-auto text-[11px] text-muted-foreground hover:text-foreground">
          {r ? "Edit" : "Write it"}
        </Link>
      </div>
      {r ? (
        <dl className="grid grid-cols-[7rem_minmax(0,1fr)] gap-x-3 gap-y-0.5 text-[12.5px]">
          <dt className="text-muted-foreground">Worked</dt>
          <dd>{r.worked || "–"}</dd>
          <dt className="text-muted-foreground">Didn't</dt>
          <dd>{r.didnt || "–"}</dd>
          <dt className="text-muted-foreground">Number moved</dt>
          <dd>{r.numberMoved || "–"}</dd>
          <dt className="text-muted-foreground">Priority</dt>
          <dd>{r.priority || "–"}</dd>
        </dl>
      ) : (
        <Quiet>Study's four-line review for this week has not been written yet.</Quiet>
      )}
    </div>
  );
}

export function StudyCard({ section, className }: { section: Section<StudyWeek>; className?: string }) {
  const s = section.data;
  return (
    <Cell label="Study" meta={s ? `${s.done}/${s.planned} blocks` : undefined} to="/study" className={className}>
      <SectionState section={section} />
      {s && (
        <div className="grid grid-cols-1 gap-5 md:grid-cols-2">
          <div className="space-y-3">
            {s.groups.length > 0 ? <StudyBars groups={s.groups} /> : <Quiet>No study blocks were planned.</Quiet>}
            <GroupRows groups={s.groups} />
            <p className="micro-label">Assessments next week</p>
            <TestList tests={s.nextTests} empty="No assessments next week." />
          </div>
          <div className="space-y-4">
            <SatBlock s={s} />
            <StudyReviewNote s={s} />
          </div>
        </div>
      )}
      {s && section.hint && (
        <div className="mt-3">
          <Hint text={section.hint} />
        </div>
      )}
    </Cell>
  );
}
