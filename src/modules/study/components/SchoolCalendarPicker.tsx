import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { errorMessage } from "@/lib/ipc";
import { api, useSchoolCalendarChoice, useSchoolCalendarOptions, type SchoolCalendarChoice } from "../api";

const NONE = "__none__";
/** Integrations lists iCal subscriptions under this pseudo-account. */
const ICS_ACCOUNT = "ics";
const encode = (c: SchoolCalendarChoice) => `${c.account}\n${c.calendarId}`;
function decode(value: string): SchoolCalendarChoice | null {
  if (value === NONE) return null;
  const [account, calendarId] = value.split("\n");
  return account && calendarId ? { account, calendarId } : null;
}

/** Pick which connected Google calendar or iCal subscription is the school timetable; picking one starts a sync. */
export function SchoolCalendarPicker() {
  const qc = useQueryClient();
  const options = useSchoolCalendarOptions().data ?? [];
  const choice = useSchoolCalendarChoice().data ?? null;
  const [busy, setBusy] = useState(false);
  const current = choice ? encode(choice) : NONE;
  const missing = choice !== null && !options.some((o) => encode(o) === current);
  const multipleAccounts = new Set(options.map((o) => o.account)).size > 1;
  const sourceLabel = (account: string) => (account === ICS_ACCOUNT ? "iCal link" : account);

  const pick = async (value: string) => {
    if (value === current) return;
    const next = decode(value);
    setBusy(true);
    try {
      await api.setSchoolCalendar(next);
      await qc.invalidateQueries({ queryKey: ["study"] });
      if (next) {
        await api.syncCalendars();
        await qc.invalidateQueries({ queryKey: ["study"] });
        toast.success("School calendar synced.");
      }
    } catch (e) {
      toast.error(errorMessage(e));
    } finally {
      setBusy(false);
    }
  };

  if (options.length === 0) {
    return (
      <p className="text-[12px] leading-relaxed text-muted-foreground">
        Connect a Google account, or subscribe to the timetable's iCal address, under Connected accounts on this page.
        Then choose the calendar that holds your timetable here.
      </p>
    );
  }

  return (
    <div className="space-y-1.5">
      <Select value={missing ? NONE : current} onValueChange={(v) => void pick(v)} disabled={busy}>
        <SelectTrigger size="sm" aria-label="School calendar" className="h-7 min-w-[240px] text-[12.5px]">
          <SelectValue placeholder="Choose a calendar" />
        </SelectTrigger>
        <SelectContent>
          <SelectItem value={NONE} className="text-[12.5px]">
            None (use an imported file)
          </SelectItem>
          {options.map((o) => (
            <SelectItem key={encode(o)} value={encode(o)} className="text-[12.5px]">
              {o.name}
              {multipleAccounts && <span className="text-muted-foreground"> · {sourceLabel(o.account)}</span>}
            </SelectItem>
          ))}
        </SelectContent>
      </Select>
      {missing && (
        <p className="text-[12px] text-needs">
          The calendar chosen before is no longer connected, so Study is using the imported file. Choose another one.
        </p>
      )}
    </div>
  );
}
