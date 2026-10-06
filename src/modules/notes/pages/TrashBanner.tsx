import { useNavigate } from "react-router";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { errorMessage } from "@/lib/ipc";
import { useTreeMutations, type PageMeta } from "../api";
import { ConfirmButton } from "../components/ConfirmButton";

export function TrashBanner({ page }: { page: PageMeta }) {
  const m = useTreeMutations();
  const navigate = useNavigate();
  const fail = (e: unknown) => toast.error(errorMessage(e));
  return (
    <div className="flex items-center gap-3 border-b bg-failed/10 px-4 py-2 text-[12.5px]">
      <span>This page is in the trash.</span>
      <Button size="xs" variant="outline" className="ml-auto" onClick={() => m.restore.mutate(page.id, { onError: fail })}>
        Restore
      </Button>
      <ConfirmButton
        message="Delete this page and its sub-pages forever? This cannot be undone."
        confirmLabel="Delete forever"
        onConfirm={() => m.purge.mutate(page.id, { onSuccess: () => navigate("/notes/trash"), onError: fail })}
      >
        Delete forever
      </ConfirmButton>
    </div>
  );
}
