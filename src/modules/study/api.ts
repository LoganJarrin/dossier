import { useEffect, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { today as localToday } from "@/lib/ipc";
import { useBackendEvent } from "@/lib/hooks";
import type {
  ResourceLink,
  SatSection,
  TimelineRow,
} from "./api-types";
import { moduleAction } from "@/lib/query";
import { studyKeyFedBy } from "./liveKeys";
import { commands, events, SETTING_KEYS } from "@/lib/bindings";

export * from "./api-types";

const KEY = "study";

/** The local day, rolling over on its own if the app is left open overnight. */
export function useToday(): string {
  const [day, setDay] = useState(localToday());
  useEffect(() => {
    const id = window.setInterval(() => {
      const now = localToday();
      setDay((prev) => (prev === now ? prev : now));
    }, 30_000);
    return () => window.clearInterval(id);
  }, []);
  return day;
}

// ---------------------------------------------------------------- queries

export const useStudyToday = (today: string) =>
  useQuery({ queryKey: [KEY, "today", today], queryFn: () => commands.studyToday(today) });

export const useStudyWeek = (monday: string) =>
  useQuery({ queryKey: [KEY, "week", monday], queryFn: () => commands.studyWeek(monday) });

export const useStudyCalendar = (from: string, to: string, today: string) =>
  useQuery({
    queryKey: [KEY, "calendar", from, to, today],
    queryFn: () => commands.studyCalendar(from, to, today),
  });

export const useStudySat = (today: string, patternWeeks: number | null) =>
  useQuery({
    queryKey: [KEY, "sat", today, patternWeeks],
    queryFn: () => commands.studySat(today, patternWeeks),
    placeholderData: (prev) => prev,
  });

export const useStudySatSummary = () =>
  useQuery({ queryKey: [KEY, "sat-summary"], queryFn: () => commands.studySatSummary() });

export const useStudyCourses = (today: string) =>
  useQuery({ queryKey: [KEY, "courses", today], queryFn: () => commands.studyCourses(today) });

export const useStudyBuild = (today: string) =>
  useQuery({ queryKey: [KEY, "build", today], queryFn: () => commands.studyBuild(today) });

export const useStudyApps = (today: string) =>
  useQuery({ queryKey: [KEY, "apps", today], queryFn: () => commands.studyApps(today) });

export const useStudyReviews = (today: string) =>
  useQuery({ queryKey: [KEY, "reviews", today], queryFn: () => commands.studyReviews(today) });

export const useStudyContent = (today: string) =>
  useQuery({ queryKey: [KEY, "content", today], queryFn: () => commands.studyContent(today) });

/** The plan's prose and targets; fixed while the app runs (the personal config is read at startup). */
export const useStudyPlan = () =>
  useQuery({ queryKey: [KEY, "plan"], queryFn: () => commands.studyPlan(), staleTime: Infinity });

export const useCalendarStatus = (today: string) =>
  useQuery({
    queryKey: [KEY, "calendar-status", today],
    queryFn: () => commands.studyCalendarStatus(today),
  });

/** A connected Google calendar, as integrations lists it. */
export interface SchoolCalendarOption {
  account: string;
  calendarId: string;
  name: string;
  isPrimary: boolean;
}

export interface SchoolCalendarChoice {
  account: string;
  calendarId: string;
}

export const useSchoolCalendarOptions = () =>
  useQuery({
    queryKey: [KEY, "school-calendars"],
    queryFn: () => commands.integrationsCalendars(),
  });

/** A connected Google account, as integrations lists it (only what Study needs). */
export interface StudyGoogleAccount {
  email: string;
  canWriteCalendar: boolean;
}

export const useStudyGoogleAccounts = () =>
  useQuery({
    queryKey: [KEY, "google-accounts"],
    queryFn: () => commands.integrationsGoogleAccounts(),
  });

export const useGcalStatus = () =>
  useQuery({ queryKey: [KEY, "gcal"], queryFn: () => commands.studyGcalStatus() });

export const useSchoolCalendarChoice = () =>
  useQuery({
    queryKey: [KEY, "school-calendar-choice"],
    queryFn: () => commands.settingsGet(SETTING_KEYS.studySchoolCalendar).then((v) => v as SchoolCalendarChoice | null),
  });

/** Study views read the synced school calendar, so refresh those (only) when integrations syncs. */
export function useStudyLive() {
  const qc = useQueryClient();
  useBackendEvent(events.integrationsUpdated, (p) => {
    void qc.invalidateQueries({ predicate: (q) => studyKeyFedBy(p.kind, q.queryKey) });
  });
}

export const useTutorSessions = (day: string) =>
  useQuery({
    queryKey: [KEY, "tutor-sessions", day],
    queryFn: () => commands.studyTutorSessionsList(day),
  });

export const useTimezoneInfo = () =>
  useQuery({ queryKey: [KEY, "tz"], queryFn: () => commands.studyTimezoneInfo() });

// ---------------------------------------------------------------- mutations

/** Every write invalidates the whole study cache: the views are cheap and derived. */
export const useStudyMutation = moduleAction([KEY]);

/**
 * Change the timezone or the reminders switch. Only the fields given are
 * written, and `timezone: ""` follows the system. Every study view refreshes
 * afterwards, because calendar times and "today" follow the zone.
 */
export function usePatchStudySettings() {
  const qc = useQueryClient();
  const save = useStudyMutation((patch: { timezone?: string; reminders?: boolean }) => commands.studySettingsPatch(patch));
  return (patch: { timezone?: string; reminders?: boolean }) =>
    save.mutate(patch, {
      // The switch reads this key through `useSetting`.
      onSuccess: (saved) => qc.setQueryData(["settings", SETTING_KEYS.studyReminders], saved.reminders),
    });
}

/**
 * Writes go to the backend as ops: one command per group of records
 * (`study_day_edit`, `study_sat_edit`, …) and one op per change.
 */
export const api = {
  setBlock: (a: { day: string; key: string; done: boolean }) => commands.studyDayEdit({ op: "set_block", ...a }),
  setBroke: (a: { day: string; broke: string }) => commands.studyDayEdit({ op: "set_broke", ...a }),
  setAbsent: (a: { day: string; absent: boolean }) => commands.studyDayEdit({ op: "set_absent", ...a }),

  calendarAdd: (a: { day: string; start: string; end: string; title: string; kind: string; className: string }) =>
    commands.studyCalendarAdd(a.day, a.start, a.end, a.title, a.kind, a.className),
  calendarRemove: (id: number) => commands.studyDayEdit({ op: "remove_event", id }),

  satBump: (a: { day: string; section: SatSection; delta: number }) => commands.studySatEdit({ op: "bump", ...a }),
  satUndo: () => commands.studySatEdit({ op: "undo" }),
  satLogError: (a: { day: string; domain: string; cause: string; note?: string }) => commands.studySatEdit({ op: "log_error", ...a }),
  satUpdateError: (a: { id: number; note: string; resolved: boolean }) => commands.studySatEdit({ op: "update_error", ...a }),
  satDeleteError: (id: number) => commands.studySatEdit({ op: "delete_error", id }),
  satLogBluebook: (a: { day: string; rw: number | null; math: number | null; notes: string }) =>
    commands.studySatEdit({ op: "log_bluebook", ...a }),
  satDeleteBluebook: (id: number) => commands.studySatEdit({ op: "delete_bluebook", id }),

  courseAdd: (name: string) => commands.studyCourseEdit({ op: "add", name }),
  courseSetDeadline: (a: { id: number; date: string }) => commands.studyCourseEdit({ op: "set_deadline", ...a }),
  courseArchive: (a: { id: number; archived: boolean }) => commands.studyCourseEdit({ op: "archive", ...a }),
  courseDelete: (id: number) => commands.studyCourseEdit({ op: "delete", id }),
  assessmentAdd: (a: { courseId: number; day: string; standard: string; score: string }) =>
    commands.studyCourseEdit({ op: "add_assessment", ...a }),
  assessmentSetScore: (a: { id: number; score: string }) => commands.studyCourseEdit({ op: "set_score", ...a }),
  assessmentFlags: (a: { id: number; reassessed?: boolean; practiced?: boolean }) =>
    commands.studyCourseEdit({ op: "set_assessment_flags", ...a }),
  assessmentDelete: (id: number) => commands.studyCourseEdit({ op: "delete_assessment", id }),
  albertAdd: (unit: string) => commands.studyCourseEdit({ op: "add_albert", unit }),
  albertFlags: (a: { id: number; before?: boolean; after?: boolean }) => commands.studyCourseEdit({ op: "set_albert_flags", ...a }),
  albertDelete: (id: number) => commands.studyCourseEdit({ op: "delete_albert", id }),
  physicsSheetSet: (a: { week: string; done: boolean; missTopics: string }) => commands.studyCourseEdit({ op: "set_sheet", ...a }),

  milestoneCycle: (slug: string) => commands.studyProgressEdit({ op: "cycle_milestone", slug }),
  buildPostSet: (a: { week: string; posted: boolean }) => commands.studyProgressEdit({ op: "set_build_post", ...a }),
  flightLog: (a: { day: string; tested: string; broke: string }) => commands.studyProgressEdit({ op: "log_flight", ...a }),
  flightDelete: (id: number) => commands.studyProgressEdit({ op: "delete_flight", id }),
  appCheckSet: (a: { key: string; on: boolean }) => commands.studyProgressEdit({ op: "set_app_check", ...a }),
  reviewSet: (a: { week: string; worked: string; didnt: string; numberMoved: string; priority: string }) =>
    commands.studyProgressEdit({ op: "set_review", ...a }),

  timelineSave: (item: Omit<TimelineRow, "inDays">) => commands.studyContentEdit({ op: "save_timeline", item }),
  timelineDelete: (id: number) => commands.studyContentEdit({ op: "delete_timeline", id }),
  resourceSave: (link: ResourceLink) => commands.studyContentEdit({ op: "save_resource", link }),
  resourceDelete: (id: number) => commands.studyContentEdit({ op: "delete_resource", id }),

  setSchoolCalendar: (choice: SchoolCalendarChoice | null) =>
    commands.studySetSchoolCalendar(choice?.account ?? null, choice?.calendarId ?? null),
  syncCalendars: () => commands.integrationsCalendarSync(),
  gcalSet: (account: string | null) => commands.studyGcalSet(account),
  gcalSync: () => commands.studyGcalSync(),
  importCalendar: (a: { path: string; today: string }) => commands.studyImportCalendar(a.path, a.today),
  importData: (a: { path: string; format: "convex" | "v1" | "dossier"; today: string }) =>
    commands.studyImport(a.path, a.format, a.today),
  exportJson: (path: string) => commands.studyExportJson(path),

  tutorLog: (a: { day: string; text: string; subjectLabel: string | null; apply: boolean }) =>
    commands.studyTutorLog(a.day, a.text, a.subjectLabel, a.apply),
  tutorSessionDelete: (id: number) => commands.studyTutorSessionDelete(id),
};
