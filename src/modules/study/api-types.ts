import type { Trajectory, ImportStatus, BlockView, NextTest, Cell, SatError, DomainPattern, Sheet, Review, ReviewsView, ImportReport, SatSection, TutorSession } from "@/lib/bindings";
export type { Trajectory, ImportStatus, BlockView, NextTest, Cell, SatError, DomainPattern, Sheet, Review, ReviewsView, ImportReport, SatSection, TutorSession };
import type { CalEvent_Serialize, CalItem_Serialize, GcalStatus_Serialize, TodayView_Serialize, WeekDay_Serialize, WeekView_Serialize, DayItems_Serialize, CalendarView_Serialize, Bluebook_Serialize, TimelineRow_Serialize, SatView_Serialize, SatSummary_Serialize, CoursesView_Serialize, BuildView_Serialize, AppsView_Serialize, ResourceLink_Serialize, ContentView_Serialize, TimezoneInfo_Serialize, TutorLog_Serialize } from "@/lib/bindings";
export type CalEvent = CalEvent_Serialize;
export type CalItem = CalItem_Serialize;
export type GcalStatus = GcalStatus_Serialize;
export type TodayView = TodayView_Serialize;
export type WeekDay = WeekDay_Serialize;
export type WeekView = WeekView_Serialize;
export type DayItems = DayItems_Serialize;
export type CalendarView = CalendarView_Serialize;
export type Bluebook = Bluebook_Serialize;
export type TimelineRow = TimelineRow_Serialize;
export type SatView = SatView_Serialize;
export type SatSummary = SatSummary_Serialize;
export type CoursesView = CoursesView_Serialize;
export type BuildView = BuildView_Serialize;
export type AppsView = AppsView_Serialize;
export type ResourceLink = ResourceLink_Serialize;
export type ContentView = ContentView_Serialize;
export type TimezoneInfo = TimezoneInfo_Serialize;
export type TutorLog = TutorLog_Serialize;

export interface Assessment {
  id: number;
  courseId: number;
  day: string;
  standard: string;
  score: string;
  scoreNum: number | null;
  reassessed: boolean;
  practiced: boolean;
  opacity: number;
  inDays: number;
}

/** A course kind from the personal config (`[[study.courses]]`). */
export type CourseKind = string;

export type Course = CoursesView["courses"][number];

// ---------------------------------------------------------------- tutor sessions (cmd_tutor.rs, tutor_log.rs)

export interface TutorMiss {
  domain: string;
  cause: string;
  note: string;
}

export interface TutorRetry {
  /** YYYY-MM-DD */
  day: string;
  subject: string;
  text: string;
}

export interface TutorLine {
  label: string;
  text: string;
}

/** A preview (`applied: false`) or the result of logging a session. */
export interface TutorOutcome {
  log: TutorLog;
  subject: string;
  /** One plain sentence per thing written. */
  summary: string[];
  warnings: string[];
  alreadyLogged: boolean;
  applied: boolean;
  sessionId: number | null;
}
