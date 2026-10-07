import type { QueryClient } from "@tanstack/react-query";
import { events } from "@/lib/bindings";

/**
 * Main window only: follow navigation requests from the tray and the notch,
 * and refetch a module after quick capture wrote to it.
 */
export function setupMainWindow({ navigate, queryClient }: { navigate: (to: string) => unknown; queryClient: QueryClient }) {
  void events.ambientNavigate.listen(({ payload: path }) => {
    if (typeof path === "string" && path.startsWith("/")) void navigate(path);
  });
  void events.ambientChanged.listen(({ payload: module }) => {
    // Every module's query keys start with its id.
    if (typeof module === "string") void queryClient.invalidateQueries({ queryKey: [module] });
  });
}
