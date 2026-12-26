// Butler's joints. Units are drawing units: he stands on y = 0, up is negative,
// x = 0 is his middle, and he is about 165 tall. Hands are positions, not
// angles; the arms bend to reach them.
export interface Pose {
  squash: number // > 0 presses the body down, < 0 stretches it
  lean: number
  bend: number // radians, bowing toward the learner
  twist: number // radians, the body turning; follows the head unless set
  stance: number // how far apart the feet are, 1 is at ease
  back: number // 0 .. 1, the left foot stepping behind
  lfoot: number // feet off the floor
  rfoot: number
  headX: number
  headY: number
  headRoll: number
  turn: number // -1 .. 1, the face turning on the head; follows the eyes unless set
  pitch: number // -1 .. 1, up and down
  lookX: number // -1 .. 1
  lookY: number
  lid: number // 0 open, 1 closed
  joy: number // cheeks pushing the eyes up; 1 leaves smiling arcs
  pupil: number // > 0 wide and tender, < 0 startled
  brow: number // > 0 worried, < 0 determined
  browY: number // > 0 raised
  smile: number // -1 .. 1
  gape: number // how open the mouth is
  round: number // 1 makes the open mouth an "o"
  lx: number // hands
  ly: number
  lz: number // toward the learner
  rx: number
  ry: number
  rz: number
  lpalm: number // 1 shows the palm, 0 the back of the hand
  rpalm: number
  lgrip: number // 0 fingers straight, 1 a fist
  rgrip: number
  show: number // turns what he is reading or writing round for the learner to see
  glasses: number
  ears: number // > 0 perked, < 0 folded back
}
export type Joint = keyof Pose

export type Tool =
  | 'none' | 'tea' | 'lens' | 'book' | 'pad' | 'exam' | 'calendar' | 'papers' | 'tray' | 'watch'

export const REST: Pose = {
  squash: 0, lean: 0, bend: 0, twist: 0, stance: 1, back: 0, lfoot: 0, rfoot: 0, headX: 0, headY: 0, headRoll: 0, turn: 0, pitch: 0, lookX: 0, lookY: 0,
  lid: 0, joy: .14, pupil: .3, brow: 0, browY: .15, smile: .8, gape: 0, round: 0, lx: -42, ly: -29, lz: 12, rx: 42, ry: -29, rz: 12, lpalm: 0, rpalm: 0, lgrip: .2, rgrip: .2, show: 0, glasses: 0, ears: 0,
}
export const JOINTS = Object.keys(REST) as Joint[]

export const clamp = (x: number, low = 0, high = 1) => Math.min(high, Math.max(low, x))
/** A smooth 0 → 1 → 0 bump while x runs from 0 to 1. */
export const pulse = (x: number) => Math.sin(Math.PI * clamp(x)) ** 2
/** A smooth 0 → 1 step while x runs from 0 to 1. */
export const ramp = (x: number) => { const u = clamp(x); return u * u * (3 - 2 * u) }

/** The last step whose time has come. Springs turn the cuts into movement. */
export function steps(t: number, first: Partial<Pose>, ...later: [from: number, pose: Partial<Pose>][]) {
  let pose = first
  for (const [from, next] of later) if (t >= from) pose = next
  return pose
}

/** Crouch, fly, land: `t` seconds into a jump of `high` units. */
export function jump(t: number, high = 14) {
  const air = .36 + high * .005
  const phase = clamp((t - .16) / air)
  return {
    height: high * 4 * phase * (1 - phase),
    squash: .13 * pulse(t / .2) - .07 * pulse((t - .14) / (air * .7)) + .1 * pulse((t - .12 - air) / .24),
  }
}
