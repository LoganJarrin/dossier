// Run with: node --experimental-strip-types --test src/components/dither-kit/frame-loop.test.ts
import { test } from "node:test"
import assert from "node:assert/strict"
import { type FrameClock, frameLoop, type NextFrame } from "./frame-loop.ts"

/** A clock the test drives by hand: frames and timers run only when asked. */
function manualClock() {
  let nextId = 1
  const frames = new Map<number, (now: number) => void>()
  const timers = new Map<number, { cb: () => void; ms: number }>()
  const clock: FrameClock = {
    requestFrame: (cb) => {
      const id = nextId++
      frames.set(id, cb)
      return id
    },
    cancelFrame: (id) => frames.delete(id),
    setTimer: (cb, ms) => {
      const id = nextId++
      timers.set(id, { cb, ms })
      return id
    },
    clearTimer: (id) => timers.delete(id as number),
  }
  const flushFrame = (now = 0) => {
    const due = [...frames.values()]
    frames.clear()
    for (const cb of due) cb(now)
  }
  const fireTimers = () => {
    const due = [...timers.values()]
    timers.clear()
    for (const t of due) t.cb()
  }
  return { clock, frames, timers, flushFrame, fireTimers }
}

test("runs frames while asked and sleeps after a stop answer", () => {
  const m = manualClock()
  const answers: NextFrame[] = ["frame", "frame", "stop"]
  let calls = 0
  frameLoop(() => answers[calls++] ?? "stop", m.clock)
  m.flushFrame()
  m.flushFrame()
  m.flushFrame()
  assert.equal(calls, 3)
  assert.equal(m.frames.size, 0, "no frame is requested once settled")
  assert.equal(m.timers.size, 0)
})

test("wake restarts a sleeping loop, and only one frame is ever pending", () => {
  const m = manualClock()
  let calls = 0
  const loop = frameLoop(() => {
    calls++
    return "stop"
  }, m.clock)
  m.flushFrame()
  loop.wake()
  loop.wake()
  assert.equal(m.frames.size, 1)
  m.flushFrame()
  assert.equal(calls, 2)
})

test("a pause waits on a timer and then asks for a frame", () => {
  const m = manualClock()
  const answers: NextFrame[] = [84, "stop"]
  let calls = 0
  frameLoop(() => answers[calls++] ?? "stop", m.clock)
  m.flushFrame()
  assert.equal(m.frames.size, 0)
  assert.deepEqual([...m.timers.values()].map((t) => t.ms), [84])
  m.fireTimers()
  assert.equal(m.frames.size, 1, "the timer only requests a frame")
  m.flushFrame()
  assert.equal(calls, 2)
})

test("wake cuts a pause short", () => {
  const m = manualClock()
  const loop = frameLoop(() => 100, m.clock)
  m.flushFrame()
  assert.equal(m.timers.size, 1)
  loop.wake()
  assert.equal(m.timers.size, 0)
  assert.equal(m.frames.size, 1)
})

test("a stopped loop never runs again, even when woken", () => {
  const m = manualClock()
  let calls = 0
  const loop = frameLoop(() => {
    calls++
    return "frame"
  }, m.clock)
  loop.stop()
  loop.wake()
  m.flushFrame()
  m.fireTimers()
  assert.equal(calls, 0)
  assert.equal(m.frames.size, 0)
})
