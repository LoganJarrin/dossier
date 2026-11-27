/**
 * What a frame asks for next: another frame, a pause of that many ms before
 * the next frame, or nothing until `wake` is called.
 */
export type NextFrame = "frame" | "stop" | number

export type FrameClock = {
  requestFrame: (cb: (now: number) => void) => number
  cancelFrame: (id: number) => void
  setTimer: (cb: () => void, ms: number) => unknown
  clearTimer: (id: unknown) => void
}

const browserClock: FrameClock = {
  requestFrame: (cb) => requestAnimationFrame(cb),
  cancelFrame: (id) => cancelAnimationFrame(id),
  setTimer: (cb, ms) => setTimeout(cb, ms),
  clearTimer: (id) => clearTimeout(id as ReturnType<typeof setTimeout>),
}

/**
 * A requestAnimationFrame loop that sleeps once a frame reports nothing left
 * to animate, so a settled chart costs no frames. `wake` restarts it at the
 * next frame (a pending pause is cut short); after `stop` it never runs again.
 * A pause always ends in a frame request, so a hidden page (no frames) stalls
 * the chain instead of waking on a timer.
 */
export function frameLoop(
  frame: (now: number) => NextFrame,
  clock: FrameClock = browserClock
) {
  let raf = 0
  let timer: unknown
  let stopped = false

  const clearPause = () => {
    if (timer === undefined) return
    clock.clearTimer(timer)
    timer = undefined
  }
  const run = (now: number) => {
    raf = 0
    const next = frame(now)
    if (stopped) return
    if (next === "frame") schedule()
    else if (typeof next === "number")
      timer = clock.setTimer(() => {
        timer = undefined
        schedule()
      }, next)
  }
  const schedule = () => {
    if (stopped || raf) return
    raf = clock.requestFrame(run)
  }

  schedule()
  return {
    wake: () => {
      clearPause()
      schedule()
    },
    stop: () => {
      stopped = true
      clearPause()
      if (raf) clock.cancelFrame(raf)
      raf = 0
    },
  }
}
