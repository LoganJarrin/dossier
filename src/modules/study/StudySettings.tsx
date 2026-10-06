import { useEffect, useState, type ReactNode } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { SETTING_KEYS } from "@/lib/bindings";
import { useSetting } from "@/lib/settings";
import { exportStudyData, importSchoolCalendar, importStudyData, type DataFormat } from "./actions";
import { useCalendarStatus, usePatchStudySettings, useTimezoneInfo, useToday } from "./api";
import { SchoolCalendarPicker } from "./components/SchoolCalendarPicker";
import { StudyBlocksSync } from "./components/StudyBlocksSync";
import { isGoogle, sourceLine } from "./lib/schoolCalendar";

function Block({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="grid grid-cols-[150px_1fr] gap-4 border-b border-hairline py-3.5 text-[13px] last:border-b-0">
      <div className="text-muted-foreground">{label}</div>
      <div className="space-y-2">{children}</div>
    </div>
  );
}

const Note = ({ children }: { children: ReactNode }) => (
  <p className="text-[12px] leading-relaxed text-muted-foreground">{children}</p>
);
const Code = ({ children }: { children: ReactNode }) => (
  <code className="rounded bg-muted px-1 py-px font-mono text-[11.5px]">{children}</code>
);

const SOURCES: { format: DataFormat; label: string; how: ReactNode }[] = [
  {
    format: "convex",
    label: "Convex export (.zip)",
    how: (
      <>
        In the Convex project of the earlier web tracker, run{" "}
        <Code>npx convex export --prod --path ~/Downloads/tracker-export.zip</Code> (drop <Code>--prod</Code> for the dev
        deployment) and pick that zip. Course links are kept.
      </>
    ),
  },
  {
    format: "v1",
    label: "v1 prototype (localStorage)",
    how: (
      <>
        Open the old single-page tracker in the browser you used, open the developer console and run{" "}
        <Code>copy(localStorage.getItem(KEY))</Code> with the key it saved under, then paste into a new file such as{" "}
        <Code>tracker-v1.json</Code> and pick it.
      </>
    ),
  },
  {
    format: "dossier",
    label: "Dossier export (.json)",
    how: <>A file made with "Export" below, for moving between machines or restoring a backup.</>,
  },
];

/** Settings → Study: timezone, reminders, the school calendar, and data in and out. */
export function StudySettings() {
  const qc = useQueryClient();
  const today = useToday();
  const tz = useTimezoneInfo().data;
  const status = useCalendarStatus(today).data;
  const reminders = useSetting<boolean>(SETTING_KEYS.studyReminders, false);
  const patch = usePatchStudySettings();
  const [zone, setZone] = useState("");
  useEffect(() => setZone(tz?.configured ?? ""), [tz?.configured]);

  const commitZone = () => {
    const value = zone.trim();
    if (value === (tz?.configured ?? "")) return;
    if (value !== "" && !tz?.zones.includes(value)) {
      setZone(tz?.configured ?? "");
      return;
    }
    patch({ timezone: value });
  };

  return (
    <div>
      <Block label="Timezone">
        <Input
          list="study-tz"
          className="max-w-[280px]"
          placeholder={`System (${tz?.system ?? "unknown"})`}
          value={zone}
          onChange={(e) => setZone(e.target.value)}
          onBlur={commitZone}
        />
        <datalist id="study-tz">{tz?.zones.map((z) => <option key={z} value={z} />)}</datalist>
        <Note>
          School calendar times are shown in this zone. Leave it empty to follow the system, currently{" "}
          {tz?.effective ?? "…"}. A synced Google calendar follows a change at once; an imported file needs importing again.
        </Note>
      </Block>

      <Block label="Reminders">
        <label className="flex items-center gap-2.5">
          <Switch checked={reminders} onCheckedChange={(on) => patch({ reminders: on })} />
          <span>Gentle reminders</span>
        </label>
        <Note>
          Off by default. When on, Dossier sends one notification when a tracked assessment is three days out or closer and
          not yet practiced, and one on Sunday evening if the weekly review is still empty.
        </Note>
      </Block>

      <Block label="School calendar">
        <SchoolCalendarPicker />
        <span className="block text-[12px] text-muted-foreground">
          {sourceLine(status)}
          {status && status.eventCount > 0 && ` · ${status.eventCount.toLocaleString()} events`}
          {status?.stale && (isGoogle(status) ? " · the sync is behind" : " · today is past the last imported day")}
        </span>
        <Note>
          Choose the Google calendar your school publishes the timetable to, or a calendar subscribed by its iCal
          address. Dossier reads it live from the sync, from a week back to four months ahead, so new semesters and
          changed rooms show up on their own.
        </Note>
        <details className="group pt-1">
          <summary className="cursor-pointer text-[12px] text-muted-foreground hover:text-foreground">
            No Google account? Import a file instead
          </summary>
          <div className="space-y-2 pt-2">
            <Button size="sm" variant="outline" onClick={() => importSchoolCalendar(qc)}>
              Import calendar file…
            </Button>
            <Note>
              In Google Calendar on the web, open Settings, then Import &amp; export, then Export. That downloads a{" "}
              <Code>.ics.zip</Code> you can pick here as is. A single calendar's <Code>.ics</Code> works too, and so does
              an earlier tracker's <Code>calendar.json</Code>. Each import replaces the previous one, and a file
              is only used while no Google calendar is chosen above.
            </Note>
          </div>
        </details>
      </Block>

      <Block label="Google Calendar">
        <span className="block">Put study blocks on Google Calendar</span>
        <StudyBlocksSync />
        <Note>
          Off by default. When you choose an account, Dossier creates one calendar there called “Dossier · Study” and keeps
          today and the next six days of timed study blocks on it, each with a reminder five minutes before. Ticked blocks
          get a ✓, and blocks that drop out of the plan are removed. Dossier only ever writes to that one calendar, and
          turning this off leaves it in Google for you to keep or delete.
        </Note>
      </Block>

      <Block label="Import data">
        <Note>Importing replaces all study data in Dossier. Export first if there is anything here worth keeping.</Note>
        {SOURCES.map((s) => (
          <div key={s.format} className="space-y-1 pt-1">
            <Button size="sm" variant="outline" onClick={() => importStudyData(qc, s.format)}>
              {s.label}…
            </Button>
            <Note>{s.how}</Note>
          </div>
        ))}
      </Block>

      <Block label="Export">
        <Button size="sm" variant="outline" onClick={() => exportStudyData()}>
          Export study data…
        </Button>
        <Note>One JSON file with every study table, the plan timelines, resource links and the imported calendar.</Note>
      </Block>
    </div>
  );
}
