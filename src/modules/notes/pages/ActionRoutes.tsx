import { useEffect, useRef } from "react";
import { useNavigate } from "react-router";
import { useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import { errorMessage } from "@/lib/ipc";
import { notesApi, notesKeys, openDaily } from "../api";

/** Runs one async action on mount, then replaces the URL with its result. */
function useRedirectOnce(action: () => Promise<string>) {
  const navigate = useNavigate();
  const ran = useRef(false);
  useEffect(() => {
    if (ran.current) return;
    ran.current = true;
    action()
      .then((to) => navigate(to, { replace: true }))
      .catch((e) => {
        toast.error(errorMessage(e));
        navigate("/notes", { replace: true });
      });
  }, [action, navigate]);
}

/** /notes/new — used by the ⌘K "New page" command. */
export function NewPageRoute() {
  const qc = useQueryClient();
  useRedirectOnce(async () => {
    const page = await notesApi.create({});
    qc.setQueryData(notesKeys.page(page.id), page);
    void qc.invalidateQueries({ queryKey: notesKeys.tree });
    return `/notes/${page.id}`;
  });
  return null;
}

/** /notes/today — used by the ⌘K command and the Home widget. */
export function TodayRoute() {
  const qc = useQueryClient();
  useRedirectOnce(async () => `/notes/${await openDaily(qc)}`);
  return null;
}
