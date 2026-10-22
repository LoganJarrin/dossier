import { usePendingHelp, type HelpRequest } from "./api";
import { orderForThread } from "./format";
import { HelpRequestCard } from "./HelpRequestCard";

/** Pending help requests across threads, for the Agents page. */
export function HelpInbox() {
  const pending = usePendingHelp();
  const list = pending.data ?? [];
  if (list.length === 0) return null;
  return (
    <section className="border-b px-6 py-3">
      <p className="micro-label mb-2 text-needs">Needs you · {list.length} help {list.length === 1 ? "request" : "requests"}</p>
      <div className="grid gap-2 lg:grid-cols-2">
        {list.map((r) => <HelpRequestCard key={r.id} request={r} showThread />)}
      </div>
    </section>
  );
}

/** A thread's help requests, open ones first. */
export function ThreadHelp({ requests }: { requests: HelpRequest[] }) {
  const list = orderForThread(requests);
  if (list.length === 0) return null;
  return (
    <div className="space-y-2">
      {list.map((r) => <HelpRequestCard key={r.id} request={r} />)}
    </div>
  );
}
