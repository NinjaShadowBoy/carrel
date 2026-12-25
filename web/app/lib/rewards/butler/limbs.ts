// Arms, legs and the tail: soft tubes around joints in space.
import { COLORS as C, type Brush } from './brush'
import { clamp, ramp } from './pose'
import { distance, joint, mix, nearness, point, wrap, type Point } from './space'

export type Joints = readonly [Point, Point, Point]
const STEPS = 60, CAP = 48

/** A point `t` of the way along a limb; the curve rounds the middle joint. */
export function along([a, m, b]: Joints, t: number): Point {
  const s = 1 - t, k = .8
  const bend = (p: 'x' | 'y' | 'z') => s * s * a[p] + 2 * s * t * (m[p] + (m[p] - (a[p] + b[p]) / 2) * k) + t * t * b[p]
  return point(bend('x'), bend('y'), bend('z'))
}

/** The outline of a limb between `from` and `to`, with round ends unless `cut`. */
export function tube(joints: Joints, radius: (t: number) => number, from = 0, to = 1, cut = false) {
  const spine = Array.from({ length: STEPS + 1 }, (_, i) => along(joints, from + (to - from) * i / STEPS))
  const edge = (i: number, turn: number) => {
    const p = spine[i]!, a = spine[Math.max(0, i - 1)]!, b = spine[Math.min(STEPS, i + 1)]!
    const angle = Math.atan2(b.y - a.y, b.x - a.x) + turn, r = radius(from + (to - from) * i / STEPS) * nearness(p.z)
    return [p.x + Math.cos(angle) * r, p.y + Math.sin(angle) * r] as const
  }
  const path = new Path2D()
  const quarter = Math.PI / 2
  for (let i = 0; i <= STEPS; i++) path.lineTo(...edge(i, -quarter))
  if (!cut) for (let i = 1; i < CAP; i++) path.lineTo(...edge(STEPS, -quarter + i * Math.PI / CAP))
  for (let i = STEPS; i >= 0; i--) path.lineTo(...edge(i, quarter))
  for (let i = 1; i < CAP; i++) path.lineTo(...edge(0, quarter + i * Math.PI / CAP))
  path.closePath()
  // Where a limb folds tightly its outline crosses itself; discs along the way
  // keep the outside of the bend round. A cut end stays flat.
  let left = 0
  for (let i = STEPS - 1; i > 0; i--) {
    const p = spine[i]!, r = radius(from + (to - from) * i / STEPS) * nearness(p.z)
    left += Math.hypot(spine[i + 1]!.x - p.x, spine[i + 1]!.y - p.y)
    if (cut && left < r) continue
    path.moveTo(p.x + r, p.y)
    path.arc(p.x, p.y, r, 0, 2 * Math.PI)
  }
  return path
}

/** Light falls from the upper left, so the far edge of every shape is darker. */
export function solid(b: Brush, shape: Path2D, light: string, dark: string, dx = 3, dy = 3) {
  const { c } = b
  c.fillStyle = dark
  c.fill(shape)
  c.save()
  c.clip(shape)
  c.translate(-dx, -dy)
  c.fillStyle = light
  c.fill(shape)
  c.restore()
}

export interface Arm {
  side: 1 | -1
  joints: Joints
  /** Which way the forearm points, 0 being up. */
  angle: number
  /** How far the hand turns from there. */
  wrist: number
  palm: number
  grip: number
  /** Where along the arm its sleeve passes in front of the chest; 1 if it never does. */
  emerges: number
}

export function arm(side: 1 | -1, socket: Point, hand: Point): Joints {
  // The shoulder itself moves toward a far reach, as a shoulder blade does.
  const far = distance(socket, hand)
  const shoulder = mix(socket, hand, clamp((far - 40) / 400, 0, .1))
  return [shoulder, joint(shoulder, hand, 25, point(side * .9, .7, -.5)), hand]
}

/** Which way a forearm points, 0 being up. */
export function forearm(joints: Joints) {
  const end = joints[2], before = along(joints, .8)
  return Math.atan2(end.y - before.y, end.x - before.x) + Math.PI / 2
}

export const sleeveRadius = (t: number) => 12 - 3.4 * ramp(t * 1.1)

export const sleeveShape = ({ joints }: Arm, from = 0) => tube(joints, sleeveRadius, from, 1, true)

export function sleeve(b: Brush, arm: Arm, from = 0) {
  solid(b, sleeveShape(arm, from), C.coat, C.coatShade, 2.4, 2.6)
}

/** What the arm darkens on the coat behind it. */
export function sleeveShadow(b: Brush, { joints }: Arm, coat: Path2D) {
  b.c.save()
  b.c.clip(coat)
  b.c.fillStyle = C.coatDark
  b.at(-1, 2.6, 0, () => b.c.fill(tube(joints, t => sleeveRadius(t) * (.55 + .5 * ramp(t * 1.6)), .18)))
  b.c.restore()
}

const trouserRadius = (t: number) => 14.5 - 2.4 * t

const SEAT = 'M-28 0C-27.5-5-27.5-9-27.5-14L27.5-14C27.5-9 27.5-5 28 0C27 6 23 10 18 12L9 11.5C6 9.4 3 8.6 0 8.6C-3 8.6-6 9.4-9 11.5L-18 12C-23 10-27 6-28 0Z'

export interface Leg {
  side: 1 | -1
  hip: Point
  ankle: Point
  /** Lets the toes hang. */
  droop: number
}

/** Shoes and trousers. The cloth is one shape, so no seam shows where the legs
 * meet the seat, which `place` puts on his hips. */
export function trousers(b: Brush, legs: Leg[], place: (x: number, y: number) => Point) {
  const cloth = wrap(SEAT, place)
  const bent = legs.map(({ side, hip, ankle }): Joints => [hip, joint(hip, ankle, 13.5, point(side * .16, 0, 1)), ankle])
  for (const joints of bent) cloth.addPath(tube(joints, trouserRadius, 0, 1, true))
  for (const l of legs) shoe(b, l.side, l.ankle, l.droop)
  solid(b, cloth, C.trousers, C.trousersShade, 3.2, 0)
  legs.forEach(({ side, ankle }, i) => {
    // The pressed crease catches the light, and bends with the knee.
    const crease = new Path2D()
    for (let t = .3; t < .84; t += .06) {
      const p = along(bent[i]!, t)
      crease.lineTo(p.x - 1.5 + side, p.y)
    }
    b.c.strokeStyle = C.trousersLight
    b.c.lineWidth = 1.3
    b.c.stroke(crease)
    const above = along(bent[i]!, .8)
    b.at(ankle.x, ankle.y, Math.atan2(ankle.y - above.y, ankle.x - above.x) - Math.PI / 2, () => {
      b.path('M-12-5.4Q0-2.4 12-5.4L12.4-3Q0 0-12.4-3Z', C.trousersShade) // the turn-up's shadow
      const cuff = 'M-11.4-4.2Q0-1.2 11.4-4.2 12.9-4.4 13 -3L13.2 1.4Q13.2 2.6 12 3 0 6.4-12 3-13.2 2.6-13.2 1.4L-13-3Q-12.9-4.4-11.4-4.2Z'
      solid(b, new Path2D(cuff), C.trousersLight, C.trousers, 3.2, .8)
    }, nearness(ankle.z))
  })
}

function shoe(b: Brush, side: 1 | -1, ankle: Point, droop: number) {
  b.at(ankle.x, ankle.y, 0, () => b.at(0, 0, droop, () => {
    b.path('M-10-3H10C15-1 19 3 19 8 19 10 18 11 16 11H-9C-11 11-12 10-12 8Z', C.shoe)
    b.path('M-12 8H19C19 10 18 11.5 16 11.5H-9C-11 11.5-12 10-12 8Z', C.sole)
    b.path('M9 0C13 1 15 3 16 5.5 13 5 10 3.5 7 1Z', C.shoeLight)
  }, side, 1), nearness(ankle.z))
}
