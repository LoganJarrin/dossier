import { useState } from "react";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { Input } from "@/components/ui/input";
import { cn } from "@/lib/utils";

const EMOJI = [
  "📝", "📓", "📔", "📚", "🗓️", "✅", "💡", "🧠", "🧪", "🛠️",
  "🐛", "🚀", "🎯", "📌", "🔖", "🔗", "🗂️", "📦", "🧭", "🗺️",
  "💬", "📣", "⚠️", "🔒", "⭐", "🔥", "🌱", "🌊", "🏋️", "🍎",
  "☕", "🎵", "🎨", "📷", "✈️", "🏠", "💼", "💰", "📈", "🤖",
];

interface IconPickerProps {
  icon: string | null;
  onChange: (icon: string) => void;
  className?: string;
  placeholder?: string;
}

/** Small emoji grid plus a free-text field for any other emoji. */
export function IconPicker({ icon, onChange, className, placeholder = "Add icon" }: IconPickerProps) {
  const [open, setOpen] = useState(false);
  const [custom, setCustom] = useState("");
  const pick = (v: string) => {
    onChange(v);
    setOpen(false);
    setCustom("");
  };
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger asChild>
        <button
          className={cn(
            "rounded-md transition-colors hover:bg-muted",
            icon ? "text-[40px] leading-none" : "px-1.5 py-0.5 text-[12.5px] text-muted-foreground",
            className,
          )}
          aria-label={icon ? "Change icon" : "Add icon"}
        >
          {icon ?? placeholder}
        </button>
      </PopoverTrigger>
      <PopoverContent align="start" className="w-[300px]">
        <div className="grid grid-cols-10 gap-0.5">
          {EMOJI.map((e) => (
            <button
              key={e}
              onClick={() => pick(e)}
              className="grid size-7 place-items-center rounded text-[17px] hover:bg-muted"
            >
              {e}
            </button>
          ))}
        </div>
        <form
          className="flex items-center gap-2"
          onSubmit={(ev) => {
            ev.preventDefault();
            const v = [...custom.trim()].slice(0, 4).join("");
            if (v) pick(v);
          }}
        >
          <Input
            value={custom}
            onChange={(e) => setCustom(e.target.value)}
            placeholder="Or type an emoji"
            className="h-7 text-[12.5px]"
          />
          {icon && (
            <button
              type="button"
              onClick={() => pick("")}
              className="shrink-0 text-[12px] text-muted-foreground hover:text-foreground"
            >
              Remove
            </button>
          )}
        </form>
      </PopoverContent>
    </Popover>
  );
}
