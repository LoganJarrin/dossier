import "@/lib/us-locale";
import React from "react";
import ReactDOM from "react-dom/client";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider } from "react-router";
import { router } from "@/app/router";
import { initTheme } from "@/lib/theme";
import { pauseQueriesWhileHidden } from "@/lib/windowVisibility";
import { MODULES } from "@/app/registry";
import "./index.css";

initTheme();

// Backend events keep data fresh, so a minute of staleness only spares refetches.
const queryClient = new QueryClient({
  defaultOptions: { queries: { staleTime: 60_000, refetchOnWindowFocus: true, retry: 1 } },
});
pauseQueriesWhileHidden();

for (const m of MODULES) m.setupMainWindow?.({ navigate: (to) => router.navigate(to), queryClient });

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <QueryClientProvider client={queryClient}>
      <RouterProvider router={router} />
    </QueryClientProvider>
  </React.StrictMode>,
);
