import { cn } from "@/lib/utils";
import { HERO_SCENES, useHeroScene } from "./heroScene";

export function SkySettings() {
  const { scene, setScene } = useHeroScene();
  return (
    <div>
      <div className="micro-label mb-1.5">Lighthouse sky</div>
      <div className="inline-flex rounded-md border p-0.5">
        {HERO_SCENES.map((s) => (
          <button
            key={s.id}
            onClick={() => setScene(s.id)}
            className={cn(
              "rounded px-3 py-1 text-[12.5px] text-muted-foreground",
              scene === s.id && "bg-accent text-foreground",
            )}
          >
            {s.label}
          </button>
        ))}
      </div>
      <p className="mt-2 text-[12px] text-muted-foreground">
        Time of day changes the sky from dawn to night. Match theme shows night in dark mode and day in light mode.
      </p>
    </div>
  );
}
