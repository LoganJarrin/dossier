import { useState } from "react";
import { Trash2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { Switch } from "@/components/ui/switch";
import { useAddSource, useDeleteSource, useNewsSources, useSetSourceEnabled, type FeedKind } from "../api";
import { timeAgo } from "@/lib/format";

const KIND_LABEL: Record<FeedKind, string> = {
  lab: "First-party lab",
  press: "Press",
  research: "Research",
  commentary: "Commentary",
  aggregator: "Aggregator",
};

function AddFeed() {
  const add = useAddSource();
  const [name, setName] = useState("");
  const [url, setUrl] = useState("");
  const [kind, setKind] = useState<FeedKind>("press");
  const submit = () => {
    if (!name.trim() || !url.trim()) return;
    add.mutate(
      { name: name.trim(), url: url.trim(), kind },
      {
        onSuccess: () => {
          setName("");
          setUrl("");
        },
      },
    );
  };
  return (
    <div className="flex flex-wrap items-center gap-2">
      <Input value={name} onChange={(e) => setName(e.target.value)} placeholder="Name" className="h-8 w-40 text-[12.5px]" />
      <Input
        value={url}
        onChange={(e) => setUrl(e.target.value)}
        onKeyDown={(e) => e.key === "Enter" && submit()}
        placeholder="https://example.com/feed.xml"
        className="h-8 min-w-48 flex-1 font-mono text-[12.5px]"
      />
      <Select value={kind} onValueChange={(v) => setKind(v as FeedKind)}>
        <SelectTrigger size="sm" className="w-40">
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          {(Object.keys(KIND_LABEL) as FeedKind[]).map((k) => (
            <SelectItem key={k} value={k}>
              {KIND_LABEL[k]}
            </SelectItem>
          ))}
        </SelectContent>
      </Select>
      <Button size="sm" onClick={submit} disabled={add.isPending || !name.trim() || !url.trim()}>
        Add feed
      </Button>
    </div>
  );
}

export function NewsSources() {
  const sources = useNewsSources().data ?? [];
  const setEnabled = useSetSourceEnabled();
  const remove = useDeleteSource();

  return (
    <div className="space-y-3">
      <p className="text-[12.5px] leading-relaxed text-muted-foreground">
        Feeds are fetched every two hours. Stories covered by several outlets are grouped together, and the morning
        briefing keeps what a lab says about its own work separate from independent reporting, so the kind you choose
        for a feed matters.
      </p>
      <ul className="divide-y rounded-lg border">
        {sources.map((s) => (
          <li key={s.id} className="flex items-center gap-3 px-3 py-1.5 text-[12.5px]">
            <Switch
              size="sm"
              checked={s.enabled}
              onCheckedChange={(enabled) => setEnabled.mutate({ id: s.id, enabled })}
              aria-label={`Use ${s.name}`}
            />
            <span className="min-w-0 flex-1 truncate">
              {s.name}
              <span className="ml-2 text-faint">{KIND_LABEL[s.kind]}</span>
            </span>
            {s.lastError ? (
              <span className="max-w-56 truncate text-[11.5px] text-failed" title={s.lastError}>
                {s.lastError}
              </span>
            ) : (
              <span className="text-[11.5px] text-faint">{s.lastFetched ? timeAgo(s.lastFetched) : ""}</span>
            )}
            {!s.builtin && (
              <Button size="icon-xs" variant="ghost" aria-label={`Remove ${s.name}`} onClick={() => remove.mutate(s.id)}>
                <Trash2 />
              </Button>
            )}
          </li>
        ))}
      </ul>
      <AddFeed />
    </div>
  );
}
