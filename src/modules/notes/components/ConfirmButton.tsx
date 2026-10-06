import { useState, type ReactNode } from "react";
import { Button } from "@/components/ui/button";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";

interface ConfirmButtonProps {
  children: ReactNode;
  message: string;
  confirmLabel?: string;
  onConfirm: () => void;
  size?: "xs" | "sm";
  variant?: "ghost" | "destructive" | "outline";
}

/** A destructive action that asks once in a small popover (no window.confirm). */
export function ConfirmButton({
  children,
  message,
  confirmLabel = "Delete",
  onConfirm,
  size = "xs",
  variant = "destructive",
}: ConfirmButtonProps) {
  const [open, setOpen] = useState(false);
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger asChild>
        <Button size={size} variant={variant}>
          {children}
        </Button>
      </PopoverTrigger>
      <PopoverContent align="end" className="w-64">
        <p className="text-[12.5px]">{message}</p>
        <div className="flex justify-end gap-1.5">
          <Button size="xs" variant="ghost" onClick={() => setOpen(false)}>
            Cancel
          </Button>
          <Button
            size="xs"
            variant="destructive"
            onClick={() => {
              setOpen(false);
              onConfirm();
            }}
          >
            {confirmLabel}
          </Button>
        </div>
      </PopoverContent>
    </Popover>
  );
}
