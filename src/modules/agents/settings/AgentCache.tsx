import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { errorMessage } from "@/lib/ipc";
import { api } from "../api";
import { shortPath } from "../format";
import { formatBytes } from "@/lib/format";

const CACHE_KEY = ["agents", "cache"] as const;

/** Settings → Agents: the shared tool cache agents write to, and a button to clear it. */
export function AgentCache() {
  const qc = useQueryClient();
  const info = useQuery({ queryKey: CACHE_KEY, queryFn: api.cacheInfo });
  const clear = useMutation({
    mutationFn: api.cacheClear,
    onSuccess: (next) => {
      qc.setQueryData(CACHE_KEY, next);
      toast.success("Agent caches cleared");
    },
    onError: (e) => toast.error(errorMessage(e)),
  });
  const data = info.data;
  const onClear = () => {
    if (confirm("Clear every agent cache? The next build in each repository downloads its packages and crates again.")) clear.mutate();
  };
  return (
    <div className="rounded-lg border bg-card p-4 text-[12.5px]">
      <p className="font-medium">Sandbox and agent caches</p>
      <p className="mt-1 text-muted-foreground">
        Every agent runs inside Claude Code's sandbox, so its commands can read only its worktree, the original checkout and your
        toolchains, and can write only to the worktree and this cache. Package managers and build tools keep their caches here
        instead of in your home folder, and runs share it.
      </p>
      {info.isError && <p className="mt-2 text-failed">{errorMessage(info.error)}</p>}
      {data && (
        <p className="mt-2 font-mono text-[11.5px] text-muted-foreground">
          {shortPath(data.path)} · <span className="tabular">{data.exists ? formatBytes(data.bytes) : "empty"}</span>
        </p>
      )}
      <div className="mt-3 flex gap-2">
        <Button size="sm" variant="outline" onClick={() => info.refetch()} disabled={info.isFetching}>Refresh size</Button>
        <Button size="sm" variant="outline" onClick={onClear} disabled={!data?.exists || clear.isPending}>
          {clear.isPending ? "Clearing…" : "Clear agent caches"}
        </Button>
      </div>
    </div>
  );
}
