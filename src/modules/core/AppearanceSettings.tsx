import { useTheme, type ThemeMode } from "@/lib/theme";
import { cn } from "@/lib/utils";

export function AppearanceSettings() {
  const { mode, setMode } = useTheme();
  return (
    <div>
      <div className="micro-label mb-1.5">Theme</div>
      <div className="inline-flex rounded-md border p-0.5">
        {(["system", "dark", "light"] as ThemeMode[]).map((m) => (
          <button
            key={m}
            onClick={() => setMode(m)}
            className={cn(
              "rounded px-3 py-1 text-[12.5px] capitalize text-muted-foreground",
              mode === m && "bg-accent text-foreground",
            )}
          >
            {m}
          </button>
        ))}
      </div>
    </div>
  );
}
