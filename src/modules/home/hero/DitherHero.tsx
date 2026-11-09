import { useEffect, useRef } from "react";
import { cn } from "@/lib/utils";
import { useHeroScene, scenePhase } from "@/modules/home/hero/heroScene";
import { paintScene, type Phase } from "./dither-scene";

const W = 360;
const H = 150;
const FPS = 6;

type Props = { className?: string; phase?: Phase; children?: React.ReactNode };

/**
 * The Home hero: a low-resolution dithered landscape scaled up with
 * nearest-neighbour sampling, fading into the app background at the bottom.
 * Animation pauses when the window is hidden or reduced motion is preferred.
 */
export function DitherHero({ className, phase, children }: Props) {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const scene = useHeroScene((st) => st.scene);

  useEffect(() => {
    const canvas = canvasRef.current;
    const ctx = canvas?.getContext("2d");
    if (!canvas || !ctx) return;
    const image = ctx.createImageData(W, H);
    const reduce = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    const start = performance.now();
    let raf = 0;
    let last = 0;

    const draw = (now: number) => {
      const p = phase ?? scenePhase(scene);
      paintScene(image.data, W, H, (now - start) / 1000 + 40, p);
      ctx.putImageData(image, 0, 0);
    };

    const loop = (now: number) => {
      raf = requestAnimationFrame(loop);
      if (document.hidden || now - last < 1000 / FPS) return;
      last = now;
      draw(now);
    };

    draw(performance.now());
    if (!reduce) raf = requestAnimationFrame(loop);
    return () => cancelAnimationFrame(raf);
  }, [phase, scene]);

  return (
    <div className={cn("relative overflow-hidden", className)}>
      <canvas
        ref={canvasRef}
        width={W}
        height={H}
        aria-hidden
        className="pixelated absolute inset-0 h-full w-full object-cover"
        style={{
          maskImage: "linear-gradient(to bottom, black 55%, transparent 100%)",
          WebkitMaskImage: "linear-gradient(to bottom, black 55%, transparent 100%)",
        }}
      />
      <div className="relative h-full">{children}</div>
    </div>
  );
}
