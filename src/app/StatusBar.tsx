import { STATUS_ITEMS } from "./registry";

/** Bottom bar: "1 needs you · 3 working · Queued (3)" on the left (agents module). */
export function StatusBar() {
  return (
    <footer className="flex h-7 shrink-0 items-center gap-4 border-t bg-sidebar px-3 text-[11.5px] text-muted-foreground">
      {STATUS_ITEMS.map((Item, i) => (
        <Item key={i} />
      ))}
      <span className="ml-auto font-mono text-faint">dossier</span>
    </footer>
  );
}
