// Butler's joints. Units are drawing units: he stands on y = 0, up is negative,
// x = 0 is his middle, and he is about 165 tall. Hands are positions, not
// angles; the arms bend to reach them.
export interface Pose {
  squash: number // > 0 presses the body down, < 0 stretches it
  lean: number
  headX: number
  headY: number
  headRoll: number
  lookX: number // -1 .. 1
  lookY: number
  lid: number // 0 open, 1 closed
  joy: number // 1 turns the eyes into smiling arcs
  brow: number // > 0 worried, < 0 determined
  smile: number // -1 .. 1
  gape: number // how open the mouth is
  lx: number // hands
  ly: number
  rx: number
  ry: number
  glasses: number
  ears: number // > 0 perked, < 0 folded back
}
export type Joint = keyof Pose

export type Tool =
  | 'none' | 'lens' | 'book' | 'pad' | 'exam' | 'calendar' | 'papers' | 'tray' | 'watch'

export const REST: Pose = {
  squash: 0, lean: 0, headX: 0, headY: 0, headRoll: 0, lookX: 0, lookY: 0, lid: 0, joy: 0,
  brow: 0, smile: .6, gape: 0, lx: -43, ly: -29, rx: 43, ry: -29, glasses: 0, ears: 0,
}
export const JOINTS = Object.keys(REST) as Joint[]

export const clamp = (x: number, low = 0, high = 1) => Math.min(high, Math.max(low, x))
/** A smooth 0 → 1 → 0 bump while x runs from 0 to 1. */
export const pulse = (x: number) => Math.sin(Math.PI * clamp(x)) ** 2
/** A smooth 0 → 1 step while x runs from 0 to 1. */
export const ramp = (x: number) => { const u = clamp(x); return u * u * (3 - 2 * u) }

/** The coat dips before liftoff and on landing while the feet stay planted. */
export function jump(t: number) {
  const phase = clamp((t - .16) / .42)
  return {
    height: 13 * 4 * phase * (1 - phase),
    bend: 7 * pulse(t / .16) + 5 * pulse((t - .58) / .21),
  }
}
