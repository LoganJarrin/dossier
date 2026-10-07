import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { errorMessage } from "@/lib/ipc";
import { ambientApi, type AmbientSettings as Settings } from "./api";

const KEY = ["ambient", "settings"] as const;

function ShortcutField({ settings }: { settings: Settings }) {
  const qc = useQueryClient();
  const [draft, setDraft] = useState(settings.shortcut);
  const save = useMutation({
    mutationFn: (s: string) => ambientApi.setShortcut(s),
    onSuccess: (next) => {
      qc.setQueryData(KEY, next);
      setDraft(next.shortcut);
    },
  });
  const error = save.error ? errorMessage(save.error) : settings.shortcutError;
  const dirty = draft.trim() !== settings.shortcut;
  return (
    <div className="text-[12.5px]">
      <span className="micro-label mb-1 block">Quick capture shortcut</span>
      <form
        className="flex items-center gap-2"
        onSubmit={(e) => {
          e.preventDefault();
          if (dirty) save.mutate(draft.trim());
        }}
      >
        <Input
          value={draft}
          onChange={(e) => setDraft(e.target.value)}
          spellCheck={false}
          placeholder="Alt+Space"
          className="w-56 font-mono text-[12px]"
          aria-invalid={error ? true : undefined}
        />
        <Button type="submit" size="sm" variant="outline" disabled={!dirty || save.isPending}>
          Save
        </Button>
        <span className="font-mono text-[12px] text-muted-foreground">{settings.shortcutPretty}</span>
      </form>
      {error ? (
        <span className="mt-1 block text-[11.5px] text-failed">{error}</span>
      ) : (
        <span className="mt-1 block text-[11.5px] text-muted-foreground">
          Opens quick capture from anywhere. Use names such as Alt, Shift, CmdOrCtrl and Space, joined with +.
        </span>
      )}
    </div>
  );
}

/** Settings → "Menu bar & notch". */
export function AmbientSettings() {
  const qc = useQueryClient();
  const q = useQuery({ queryKey: KEY, queryFn: ambientApi.settings });
  const notch = useMutation({
    mutationFn: (enabled: boolean) => ambientApi.setNotchEnabled(enabled),
    onSuccess: (next) => qc.setQueryData(KEY, next),
  });
  if (q.isError) return <p className="text-[12.5px] text-failed">{errorMessage(q.error)}</p>;
  if (!q.data) return null;
  const s = q.data;
  return (
    <div className="space-y-5">
      <p className="text-[12.5px] text-muted-foreground">
        Dossier keeps running in the menu bar when you close its window, and quitting from the menu bar or with ⌘Q ends it.
      </p>
      {s.notchSupported && (
        <label className="flex items-start justify-between gap-6 text-[12.5px]">
          <span>
            <span className="block text-foreground">Notch box</span>
            <span className="mt-0.5 block text-[11.5px] text-muted-foreground">
              A small black box around the notch shows agents that need you, what is running and your next event, and it
              opens when you point at it.
            </span>
          </span>
          <Switch
            checked={s.notchEnabled}
            disabled={notch.isPending}
            onCheckedChange={(v) => notch.mutate(v)}
          />
        </label>
      )}
      {notch.error && <p className="text-[11.5px] text-failed">{errorMessage(notch.error)}</p>}
      <ShortcutField key={s.shortcut} settings={s} />
    </div>
  );
}
