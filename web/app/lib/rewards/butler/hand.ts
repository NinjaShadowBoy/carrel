// A hand at the end of an arm: one soft mitten outline, like a glove, with
// three fingers and a thumb that grows out of the palm. The parts are filled
// together, so nothing but a short crease ever separates them.
import { COLORS as C, type Brush } from './brush'
import { along, type Arm } from './limbs'
import { clamp } from './pose'
import { nearness } from './space'

/** Which part to draw. `fingers` leaves out a thumb hidden behind what he
 * holds; `front` is only what closes over the near side: the thumb and the ball
 * of the palm it grows from, painted over the same hand behind. */
export type Part = 'all' | 'fingers' | 'front'

const KNUCKLES = -9.5 // from the wrist
const FINGER = 3.4 // half as wide as a finger

export function hand(b: Brush, { joints, side, angle, wrist, palm, grip }: Arm, part: Part = 'all') {
  const end = joints[2], before = along(joints, .8)
  const flat = Math.hypot(end.x - before.x, end.y - before.y) || 1, dz = end.z - before.z
  // An arm pointing at the learner shows a shorter hand and a rounder cuff.
  const toward = clamp(Math.abs(dz) / Math.hypot(flat, dz), 0, .9)
  const long = 1 - toward * .15
  const spread = .05 + palm * (1 - grip) * .27
  const top = KNUCKLES * long

  const fingers = [-1, 0, 1].map((i) => {
    const turn = i * spread, reach = (i ? 9 : 10.8) * (1 - grip * .5) * long
    const x = i * 4.9, y = top + Math.abs(i) * .8
    return { x, y, turn, tipX: x + Math.sin(turn) * reach, tipY: y - Math.cos(turn) * reach }
  })
  const thumb = side * (1 - 2 * palm) // passes through the middle as the hand turns over
  // A closed hand keeps its thumb beside the first finger.
  const out = thumb * (.86 + palm * .05 - grip * .3), reach = 11.8 - grip * 1.5
  const root = { x: thumb * 3.2, y: -4.2 * long }
  // It bends at its joint, back toward the fingers.
  const bend = thumb * (.13 + grip * .15)
  const step = (from: { x: number; y: number }, turn: number, far: number) => ({ x: from.x + Math.sin(turn) * far, y: from.y - Math.cos(turn) * far * long })
  const middle = step(root, out + bend, reach * .58), tip = step(middle, out - bend * 1.4, reach * .46)

  // Broad where it leaves the palm, so the two run into each other.
  const drop = [taper(root.x, root.y, 4.7, middle.x, middle.y, 3.6), taper(middle.x, middle.y, 3.6, tip.x, tip.y, 3.1)]
  const shape = part === 'front' ? drop : [palmShape(top)]
  if (part !== 'front') for (const f of fingers) shape.push(taper(f.x * .94, f.y + 2.5, FINGER - .2, f.tipX, f.tipY, FINGER))
  if (part === 'all') shape.push(...drop, web(thumb, root, middle, top))
  // Over the palm itself the thumb casts no edge, or it would look cut off.
  const edges = part === 'front' ? drop.slice(1) : shape
  const fill = (color: string, shapes: Path2D[]) => {
    b.c.fillStyle = color
    for (const s of shapes) b.c.fill(s)
  }

  b.at(end.x, end.y, angle, () => {
    if (part !== 'front') cuff(b, toward)
    b.at(0, -1, wrist, () => {
      // The dark edge is always away from the light, however the hand is held.
      const turn = angle + wrist
      b.at(.9 * Math.cos(turn) + 1.2 * Math.sin(turn), 1.2 * Math.cos(turn) - .9 * Math.sin(turn), 0, () => fill(C.pawDark, edges))
      fill(C.paw, shape)
      if (part !== 'front') for (const i of [0, 1]) crease(b, fingers[i]!, fingers[i + 1]!, spread)
      const pads = clamp(palm * 2 - 1) * clamp(1 - grip * 2.6)
      if (part === 'all' && pads > 0) {
        b.oval(0, top * .72, 5 * pads, 4 * long * pads, C.pad)
        for (const f of fingers) b.oval(f.tipX, f.tipY, 1.9 * pads, 2.3 * pads, C.pad, f.turn)
        b.oval(tip.x, tip.y, 1.8 * pads, 2.2 * pads, C.pad, out)
      }
    })
  }, nearness(end.z))
}

/** Narrow at the wrist, widest at the knuckles. */
function palmShape(top: number) {
  return new Path2D(`M-3.6 1.6C-6.4 1.2-8-1.6-8-4.6L-7.9 ${top}C-7.9 ${top - 4} 7.9 ${top - 4} 7.9 ${top}L8-4.6C8-1.6 6.4 1.2 3.6 1.6Q0 2.4-3.6 1.6Z`)
}

/** The skin between the thumb and the first finger: a hollow, not a notch. */
function web(thumb: number, root: { x: number; y: number }, middle: { x: number; y: number }, top: number) {
  const s = Math.sign(thumb) || 1, open = Math.abs(thumb), { x, y } = middle
  return new Path2D(`M0 ${top}L${s * 7.8 * open} ${top}Q${s * 7.6 * open} ${top + 2.6} ${x + s * open} ${y - 3.2}L${x} ${y}L${root.x} ${root.y}Z`)
}

/** A short line down from where two fingers part. Spread fingers need none. */
function crease(b: Brush, a: { tipX: number; tipY: number }, z: { tipX: number; tipY: number }, spread: number) {
  const gap = clamp((.16 - spread) / .08)
  if (gap <= 0) return
  const x = (a.tipX + z.tipX) / 2, y = Math.max(a.tipY, z.tipY) - 1.6
  b.line(`M${x} ${y}L${x * .94} ${y + 5 * gap}`, C.pawDark, 1.15 * gap)
}

/** A round-ended finger from one point to another. */
function taper(x0: number, y0: number, r0: number, x1: number, y1: number, r1: number) {
  const a = Math.atan2(y1 - y0, x1 - x0), path = new Path2D()
  // Where straight sides touch both ends without a corner.
  const side = Math.acos(clamp((r0 - r1) / (Math.hypot(x1 - x0, y1 - y0) || 1), -1, 1))
  path.arc(x0, y0, r0, a + side, a - side + 2 * Math.PI)
  path.arc(x1, y1, r1, a - side, a + side)
  path.closePath()
  return path
}

function cuff(b: Brush, toward: number) {
  const round = 1.5 + toward * 6
  const shape = new Path2D() // round at both ends, straight between them
  shape.ellipse(0, 3, 9.6, round, 0, 0, Math.PI)
  shape.ellipse(0, -2, 9.6, round * .8, 0, Math.PI, 2 * Math.PI)
  b.c.fillStyle = C.shirt
  b.c.fill(shape)
  b.line(`M-8.5 ${-1.4 + round * .5}Q0 ${-1.4 + round * 1.5} 8.5 ${-1.4 + round * .5}`, C.steel, 1.8)
}
