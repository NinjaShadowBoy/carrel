// His body between neck and knees: the coat, what shows of the shirt, and the
// coat tails. Everything that hangs from him is placed through a Trunk, so it
// leans, turns and bows with him and cannot come loose.
import { COLORS as C, type Brush } from './brush'
import { clamp, type Pose } from './pose'
import type { Frame } from './rig'
import { decal, point, rotate, wrap, type Point, type Turn } from './space'

const HIPS = -39
// The coat as a stack of rings: height above the floor and half width.
const RINGS = [[-94, 13], [-90, 21], [-84, 27], [-75, 31.5], [-65, 34.5], [-56, 36], [-48, 35.5], [-41, 33.5]] as const
const DEEP = .78 // depth of a ring, compared with its width

export class Trunk {
  private middle: Point
  private chest: Turn
  private seat: Turn
  readonly swell: number

  constructor(readonly p: Pose, breath: number) {
    this.chest = { yaw: p.twist, pitch: p.bend, roll: p.lean }
    this.seat = { yaw: p.twist * .45, pitch: p.bend * .2, roll: p.lean * .4 }
    // Hips go the other way than the chest, or he would topple.
    this.middle = point(-Math.sin(p.lean) * 26, HIPS + Math.max(0, p.squash) * 38, -Math.sin(p.bend) * 14)
    this.swell = 1 + breath * .012
  }

  /** A point of the upper body, given where it is when he stands straight. */
  place(x: number, y: number, z: number): Point {
    const soft = this.p.squash * .55
    const q = rotate(point(x * this.swell, y - HIPS, z), this.chest), m = this.middle
    return point(m.x + q.x * (1 + soft), m.y + q.y * (1 - soft), m.z + q.z)
  }

  /** A point that moves with his hips, given from between them. */
  hips(x: number, y: number, z: number): Point {
    const q = rotate(point(x, y, z), this.seat), m = this.middle
    return point(m.x + q.x, m.y + q.y, m.z + q.z)
  }

  half(y: number) {
    let i = 1
    while (i < RINGS.length - 1 && RINGS[i]![0] < y) i++
    const [y0, w0] = RINGS[i - 1]!, [y1, w1] = RINGS[i]!
    return w0 + (w1 - w0) * clamp((y - y0) / (y1 - y0))
  }

  /** On the front of the coat. */
  front(x: number, y: number) {
    return this.place(x, y, DEEP * Math.sqrt(Math.max(0, this.half(y) ** 2 - x * x)))
  }

  /** How far forward his chest is behind a point of the picture; 0 beside him. */
  surface(x: number, y: number) {
    if (y < RINGS[0][0] || y > HIPS + 14) return 0
    const middle = this.place(0, y, 0), w = this.half(Math.min(y, -41))
    const over = w * w - (x - middle.x) ** 2
    return over > 0 ? DEEP * Math.sqrt(over) + middle.z : 0
  }
}

/** The lapels' outer edge: what a sleeve must cover whole or not at all. */
export const LAPELS = 28

/** The coat's outline from here: the sides of its rings, closed top and bottom. */
export function coatShape(body: Trunk) {
  const { twist, lean, bend } = body.p
  const wide = Math.hypot(Math.cos(twist), Math.sin(twist) * DEEP)
  const side = (s: 1 | -1) => RINGS.map(([y, w]) => {
    const o = body.place(0, y, 0)
    return point(o.x + s * w * wide * Math.cos(lean), o.y + s * w * wide * Math.sin(lean))
  })
  // Clockwise like every limb, so that they can join in one path.
  const right = side(1), left = side(-1).reverse()
  const path = new Path2D()
  const run = (points: Point[]) => points.forEach((q, i) => {
    const next = points[i + 1]
    if (next) path.quadraticCurveTo(q.x, q.y, (q.x + next.x) / 2, (q.y + next.y) / 2)
    else path.lineTo(q.x, q.y)
  })
  path.moveTo(right[0]!.x, right[0]!.y)
  run(right)
  const hem = body.place(0, RINGS.at(-1)![0], 0), a = right.at(-1)!, z = left[0]!
  const drop = 4 + Math.max(0, Math.sin(bend)) * 9
  path.bezierCurveTo(a.x - 3, a.y + drop, hem.x + 14, hem.y + drop, hem.x, hem.y + drop)
  path.bezierCurveTo(hem.x - 14, hem.y + drop, z.x + 3, z.y + drop, z.x, z.y)
  run(left)
  const neck = body.place(0, RINGS[0][0], 0)
  path.quadraticCurveTo(neck.x, neck.y - 4, right[0]!.x, right[0]!.y)
  path.closePath()
  return path
}

// The coat hangs open: closest at the button, wider toward collar and waist.
const OPENING = 'M-18-104C-20-88-15-74-9-61C-10-54-13-48-18-34L18-34C13-48 10-54 9-61C15-74 20-88 18-104Z'
const VEST_SHADE = 'M18-104C20-88 15-74 9-61C10-54 13-48 18-34L4-34C4-50 5-80 5-104Z'
const VEST = 'M-40-110L40-110L40-43L7-39.5L0-43L-7-39.5L-40-43Z' // ends in two points
const WAIST = 'M-11-39.5L11-39.5L15-33L-15-33Z' // the trousers under it, down past the hem
const SHIRT = 'M-14-104C-12-82-8-72 0-62C8-72 12-82 14-104Z'
const LAPEL = 'M18-104C20-88 15-74 9-61C19-66 28-76 27-90L22-104Z'

export function chestDetails(b: Brush, f: Frame, body: Trunk, coat: Path2D) {
  const { c } = b, { p } = body
  const front = (x: number, y: number) => body.front(x, y)
  const paint = (d: string, color: string) => { c.fillStyle = color; c.fill(wrap(d, front)) }
  if (p.bend < .25) paint(WAIST, C.trousers) // bowing hides it
  c.save()
  c.clip(coat)
  c.save()
  paint(OPENING, C.trousers)
  c.clip(wrap(OPENING, front))
  b.at(0, 2, 0, () => paint(VEST, C.trousersShade))
  c.clip(wrap(VEST, front))
  paint(OPENING, C.vest)
  paint(VEST_SHADE, C.vestDark)
  c.restore()
  paint(SHIRT, C.shirt)
  for (const side of [-1, 1]) {
    c.fillStyle = C.coatDark
    c.fill(wrap(LAPEL, (x, y) => front(x * side, y)))
  }
  for (const y of [-58, -50]) decal(c, front, 0, y, () => b.oval(0, 0, 2.3, 2.3, C.ink))
  // The watch lives in the vest; its chain always shows.
  const from = front(1, -54), to = front(13, -50)
  b.line(`M${from.x} ${from.y}Q${(from.x + to.x) / 2} ${Math.max(from.y, to.y) + 7} ${to.x} ${to.y}`, C.brass, 1.8)
  c.restore()
  if (f.tool === 'watch') {
    const end = [p.rx - 2, p.ry - 10] as const
    b.line(`M${to.x} ${to.y}Q${(to.x + end[0]) / 2 - 4} ${Math.max(to.y, end[1]) + 14} ${end[0]} ${end[1]}`, C.brass, 1.8)
  }
}

/** What his chin darkens: the coat and the sleeves, in one go. */
export function chinShadow(b: Brush, p: Pose, chin: Point, cloth: Path2D) {
  b.c.save()
  b.c.clip(cloth)
  b.oval(chin.x + p.headX, chin.y + p.headY + 2, 48, 13, '#1b2c4e30')
  b.c.restore()
}

export function bowTie(b: Brush, f: Frame, body: Trunk) {
  const front = (x: number, y: number) => body.front(x, y)
  const flap = clamp(f.trail.y * .003, -.3, .3)
  decal(b.c, front, 0, -70, () => b.at(f.pose.headX * .2, f.pose.headY * .12, clamp(f.trail.x * .003, -.3, .3), () => {
    b.both(() => b.at(0, 0, flap, () => {
      b.path('M2-3C9-10 17-12 21-9 24-5 24 5 21 9 17 12 9 10 2 3Z', C.tie)
      b.path('M3 0C10-1 15 1 18 5 13 7 8 5 3 3Z', C.tieDark)
    }))
    b.box(-5.5, -6, 11, 12, 4.5, C.tieDark)
  }))
}

/** Two tails hang from the back of the waist, behind his legs. */
export function coatTails(b: Brush, f: Frame, body: Trunk) {
  const flare = clamp(f.weight.y * -.0035, -.1, .45), sway = clamp(f.weight.x * -.05, -7, 7)
  for (const side of [-1, 1]) {
    const inner = body.place(side * 2, -50, -22), outer = body.place(side * 33, -50, -6)
    // Cloth hangs straight down from wherever the waist has gone.
    const x = (inner.x + outer.x) / 2 + side * (5 + flare * 26) + sway, y = (inner.y + outer.y) / 2 + 39 - Math.abs(flare) * 14
    const path = new Path2D()
    path.moveTo(inner.x, inner.y)
    path.bezierCurveTo(inner.x, inner.y + 18, x - side * 11, y - 8, x - side * 7, y - 1)
    path.quadraticCurveTo(x, y + 5, x + side * 7, y - 4)
    path.bezierCurveTo(x + side * 12, y - 14, outer.x + side * 1.5, outer.y + 20, outer.x, outer.y)
    path.closePath()
    b.c.fillStyle = C.coatDeep
    b.c.fill(path)
  }
}
