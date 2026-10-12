import { useState } from "react";
import { AlertTriangle, Plus, RefreshCw } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { ICS_ACCOUNT, useIcsCalendars, useRemoveIcs, useSubscribeIcs, useSyncIcs, useUpdateCalendar, type IcsCalendar } from "../api";

const FALLBACK_COLOR = "#22d3ee";

/** Client-side check matching the backend: https or webcal, nothing else. */
export function looksLikeIcsUrl(value: string): boolean {
  const v = value.trim().toLowerCase();
  return /^(https|webcals?):\/\/[^\s/]+\.[^\s]+$/.test(v);
}

function when(iso: string | null): string {
  if (!iso) return "not synced yet";
  const d = new Date(iso);
  return `synced ${d.toLocaleDateString(undefined, { month: "short", day: "numeric" })} ${d.toLocaleTimeString(undefined, {
    hour: "numeric",
    minute: "2-digit",
  })}`;
}

function SubscriptionRow({ cal }: { cal: IcsCalendar }) {
  const update = useUpdateCalendar();
  const remove = useRemoveIcs();
  const sync = useSyncIcs();
  return (
    <li className="rounded-lg border p-3">
      <div className="flex items-center gap-2">
        <input
          type="color"
          aria-label={`Colour for ${cal.name}`}
          value={cal.color ?? FALLBACK_COLOR}
          onChange={(e) => update.mutate({ account: ICS_ACCOUNT, calendarId: cal.id, color: e.target.value })}
          className="size-4 shrink-0 cursor-pointer rounded border-0 bg-transparent p-0"
        />
        <span className="min-w-0 flex-1 truncate text-[13px] font-medium">{cal.name}</span>
        <Switch
          size="sm"
          checked={cal.visible}
          onCheckedChange={(visible) => update.mutate({ account: ICS_ACCOUNT, calendarId: cal.id, visible })}
          aria-label={`Show ${cal.name}`}
        />
        <Button size="xs" variant="ghost" disabled={sync.isPending} onClick={() => sync.mutate(cal.id)} title="Fetch it now">
          <RefreshCw />
        </Button>
        <Button
          size="xs"
          variant="ghost"
          disabled={remove.isPending}
          onClick={() => {
            if (window.confirm(`Remove ${cal.name}? Dossier forgets the link and its events.`)) remove.mutate(cal.id);
          }}
        >
          Remove
        </Button>
      </div>
      <p className="mt-1 text-[12px] text-faint tabular">
        {cal.host} · {cal.eventCount.toLocaleString()} events · {when(cal.syncedAt)}
      </p>
      {cal.lastError && (
        <p className="mt-1.5 flex items-start gap-1.5 text-[12px] text-failed">
          <AlertTriangle className="mt-0.5 size-3.5 shrink-0" />
          <span>{cal.lastError}</span>
        </p>
      )}
    </li>
  );
}

/** Settings → Connected accounts → calendars subscribed by secret iCal address. */
export function IcsSubscriptions() {
  const subscriptions = useIcsCalendars().data ?? [];
  const subscribe = useSubscribeIcs();
  const [url, setUrl] = useState("");
  const [name, setName] = useState("");
  const valid = looksLikeIcsUrl(url);

  const submit = () => {
    if (!valid) return;
    subscribe.mutate(
      { url: url.trim(), name: name.trim() || undefined },
      {
        onSuccess: () => {
          setUrl("");
          setName("");
        },
      },
    );
  };

  return (
    <div className="space-y-3">
      <p className="text-[12.5px] leading-relaxed text-muted-foreground">
        School Google Workspace accounts often block apps like Dossier from signing in. You can still bring a calendar in
        by its secret address: in Google Calendar on the web, open the calendar's settings, scroll to “Integrate
        calendar” and copy the “Secret address in iCal format”. Apple and Outlook calendars offer a similar published
        link. Dossier keeps the address in the keychain, refreshes it every 30 minutes, and shows it with your other
        calendars; you can also choose it as Study's school timetable.
      </p>
      {subscriptions.length > 0 && (
        <ul className="space-y-2">
          {subscriptions.map((c) => (
            <SubscriptionRow key={c.id} cal={c} />
          ))}
        </ul>
      )}
      <div className="space-y-2">
        <div className="flex items-center gap-2">
          <label className="w-36 shrink-0 text-[12.5px] text-muted-foreground">iCal address</label>
          <Input
            type="password"
            autoComplete="off"
            spellCheck={false}
            value={url}
            placeholder="https://calendar.google.com/calendar/ical/…/basic.ics or webcal://…"
            onChange={(e) => setUrl(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && submit()}
            className="h-8 flex-1 font-mono text-[12.5px]"
          />
        </div>
        <div className="flex items-center gap-2">
          <label className="w-36 shrink-0 text-[12.5px] text-muted-foreground">Name (optional)</label>
          <Input
            value={name}
            maxLength={120}
            placeholder="Taken from the calendar if left empty"
            onChange={(e) => setName(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && submit()}
            className="h-8 flex-1 text-[12.5px]"
          />
          <Button size="sm" variant="outline" disabled={!valid || subscribe.isPending} onClick={submit}>
            <Plus /> Subscribe
          </Button>
        </div>
        {url.trim() !== "" && !valid && (
          <p className="text-[12px] text-needs">The address should start with https:// or webcal://.</p>
        )}
        {subscribe.isPending && <p className="text-[12px] text-muted-foreground">Fetching the calendar once to check the link…</p>}
      </div>
    </div>
  );
}
