import { SlidersHorizontal } from "lucide-react";
import { create } from "zustand";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { ICS_ACCOUNT, useAccounts, useCalendars, useUpdateCalendar, type CalendarEvent } from "../api";

type FilterState = {
  hiddenAccounts: string[];
  hideCalcom: boolean;
  toggleAccount: (email: string) => void;
  toggleCalcom: () => void;
};

/** Session filter on top of the persisted per-calendar visibility. */
export const useCalendarFilter = create<FilterState>((set) => ({
  hiddenAccounts: [],
  hideCalcom: false,
  toggleAccount: (email) =>
    set((s) => ({
      hiddenAccounts: s.hiddenAccounts.includes(email)
        ? s.hiddenAccounts.filter((a) => a !== email)
        : [...s.hiddenAccounts, email],
    })),
  toggleCalcom: () => set((s) => ({ hideCalcom: !s.hideCalcom })),
}));

export function applyFilter(events: CalendarEvent[], hiddenAccounts: string[], hideCalcom: boolean) {
  return events.filter((e) =>
    e.source === "calcom" ? !hideCalcom : !hiddenAccounts.includes(e.account),
  );
}

export function CalendarFilter() {
  const { hiddenAccounts, hideCalcom, toggleAccount, toggleCalcom } = useCalendarFilter();
  const accounts = useAccounts().data ?? [];
  const calendars = useCalendars().data ?? [];
  const update = useUpdateCalendar();
  const subscriptions = calendars.filter((c) => c.account === ICS_ACCOUNT);

  return (
    <Popover>
      <PopoverTrigger asChild>
        <Button size="sm" variant="outline">
          <SlidersHorizontal /> Calendars
        </Button>
      </PopoverTrigger>
      <PopoverContent align="end" className="max-h-[420px] w-80 overflow-y-auto">
        {accounts.length === 0 && subscriptions.length === 0 && (
          <p className="text-[12.5px] text-muted-foreground">Connect a Google account in Settings to see calendars here.</p>
        )}
        {accounts.map((a) => (
          <div key={a.email} className="space-y-1">
            <label className="flex items-center gap-2 text-[12.5px] font-medium">
              <Checkbox checked={!hiddenAccounts.includes(a.email)} onCheckedChange={() => toggleAccount(a.email)} />
              <span className="size-2 rounded-full" style={{ background: a.color }} />
              <span className="truncate">{a.email}</span>
            </label>
            <div className="space-y-1 pl-6">
              {calendars
                .filter((c) => c.account === a.email)
                .map((c) => (
                  <label key={c.calendarId} className="flex items-center gap-2 text-[12.5px] text-muted-foreground">
                    <Checkbox
                      checked={c.visible}
                      disabled={update.isPending}
                      onCheckedChange={(v) =>
                        update.mutate({ account: c.account, calendarId: c.calendarId, visible: v === true })
                      }
                    />
                    <span className="size-2 rounded-sm" style={{ background: c.color ?? a.color }} />
                    <span className="truncate">{c.name}</span>
                  </label>
                ))}
            </div>
          </div>
        ))}
        {subscriptions.length > 0 && (
          <div className="space-y-1">
            <label className="flex items-center gap-2 text-[12.5px] font-medium">
              <Checkbox
                checked={!hiddenAccounts.includes(ICS_ACCOUNT)}
                onCheckedChange={() => toggleAccount(ICS_ACCOUNT)}
              />
              <span className="truncate">iCal subscriptions</span>
            </label>
            <div className="space-y-1 pl-6">
              {subscriptions.map((c) => (
                <label key={c.calendarId} className="flex items-center gap-2 text-[12.5px] text-muted-foreground">
                  <Checkbox
                    checked={c.visible}
                    disabled={update.isPending}
                    onCheckedChange={(v) =>
                      update.mutate({ account: c.account, calendarId: c.calendarId, visible: v === true })
                    }
                  />
                  <span className="size-2 rounded-sm" style={{ background: c.color ?? "#22d3ee" }} />
                  <span className="truncate">{c.name}</span>
                </label>
              ))}
            </div>
          </div>
        )}
        <label className="flex items-center gap-2 border-t pt-2 text-[12.5px] font-medium">
          <Checkbox checked={!hideCalcom} onCheckedChange={toggleCalcom} />
          <span className="size-2 rounded-full bg-[#a78bfa]" />
          Cal.com bookings
        </label>
      </PopoverContent>
    </Popover>
  );
}
