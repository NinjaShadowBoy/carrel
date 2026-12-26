// Butler the badger, drawn back to front from one Frame.
import { Brush, COLORS as C } from './brush'
import { effects } from './effects'
import { head, lensHandle } from './head'
import { along, arm, forearm, sleeve, sleeveRadius, sleeveShadow, sleeveShape, solid, trousers, tube, type Arm, type Joints } from './limbs'
import { clamp, ramp } from './pose'
import type { Frame } from './rig'
import { mix, point, type Point } from './space'
import { aim, handsWith } from './tools'
import { bowTie, chestDetails, chinShadow, coatShape, coatTails, LAPELS, Trunk } from './trunk'

/** The square of drawing units each view shows: left, top, size. */
export const VIEWS = { full: [-107, -208, 215], bust: [-72, -183, 144] } as const
export type View = keyof typeof VIEWS

const RAISED = -107 // hands above this line pass behind the head
const FACE = -62
const REACH_UP = 9 // acts are written for hands this much lower

export function paintButler(c: CanvasRenderingContext2D, size: number, view: View, f: Frame) {
  const [left, top, span] = VIEWS[view]
  const b = new Brush(c)
  c.save()
  c.scale(size / span, size / span)
  c.translate(-left, -top)
  const p = f.pose
  p.ly -= REACH_UP
  p.ry -= REACH_UP
  let lift = f.lift
  if (view === 'bust') { // small and still: raised hands and jumps stay in frame, no breathing
    f.breath = 0
    p.lx = Math.max(p.lx, -60)
    p.rx = Math.min(p.rx, 60)
    lift *= .3
  }
  if (view === 'full') b.oval(0, 0, 43 - lift * .75, 5 - lift * .08, '#2a274024')
  b.at(0, -REACH_UP, 0, () => effects(b, f))
  c.translate(0, -lift)

  const body = new Trunk(p, f.breath)
  tail(b, f, body)
  coatTails(b, f, body)
  const arms = ([-1, 1] as const).map(side => pose(side, f, body))
  const behind = arms.filter(a => a.joints[2].z < -4 && a.emerges === 1)
  for (const a of behind) sleeve(b, a)
  legs(b, f, body)
  // The upper arms belong to the coat: they go on before its lapels, and only
  // the part that comes forward is painted over them.
  const coat = coatShape(body)
  solid(b, coat, C.coat, C.coatShade, 5, 3)
  for (const a of arms) if (!behind.includes(a)) {
    sleeveShadow(b, a, coat)
    sleeve(b, a)
  }
  chestDetails(b, f, body, coat)
  const cloth = new Path2D(coat)
  for (const a of arms) if (!behind.includes(a)) cloth.addPath(sleeveShape(a))
  chinShadow(b, p, chin(body), cloth)
  // Only a hand up at his face brings its sleeve in front of his chin.
  const forward = (high: boolean) => { for (const a of arms) if (a.emerges < 1 && a.joints[2].y < FACE === high) sleeve(b, a, a.emerges) }
  forward(false)
  bowTie(b, f, body)
  head(b, f, chin(body))
  forward(true)
  handsWith(b, f.tool, p, f.t, f.grip, arms[0]!, arms[1]!)
  c.restore()
}

const chin = (body: Trunk) => body.place(0, -77, 5)

/** Bends one arm so that its hand gets where the pose wants it. */
function pose(side: 1 | -1, f: Frame, body: Trunk): Arm {
  const p = f.pose
  const [x, y, z, palm, grip, wrist] = side < 0
    ? [p.lx, p.ly, p.lz, p.lpalm, p.lgrip, f.wrists.left]
    : [p.rx, p.ry, p.rz, p.rpalm, p.rgrip, f.wrists.right]
  // A hand in front of his chest rests on it, never inside it.
  let hand = point(x, y, Math.max(z, body.surface(x, y) + 7))
  const holds = ramp(f.grip)
  if (side > 0 && f.tool === 'lens') hand = mix(hand, lensHandle(p, chin(body)), holds)
  const joints = arm(side, body.place(side * 25, -79, 0), hand)
  const angle = forearm(joints), wanted = aim(f.tool, side, p)
  // Whatever he holds decides how the hand turns, not the arm behind it.
  const turn = wanted === undefined ? wrist : wrist * (1 - holds * .8) + nearest(wanted - angle) * holds
  return { side, joints, angle, palm: clamp(palm), grip: clamp(grip), wrist: turn, emerges: hand.y < RAISED ? 1 : emerges(joints, body) }
}

/** The same turn, the short way round. */
const nearest = (angle: number) => Math.atan2(Math.sin(angle), Math.cos(angle))

function emerges(joints: Joints, body: Trunk) {
  // The shoulder stays in the coat; only a hand up at his face passes before it.
  const atFace = joints[2].y < FACE && Math.abs(joints[2].x) < 56
  for (let t = .4; t < 1; t += .02) {
    const p = along(joints, t), over = body.surface(p.x, p.y)
    if (atFace && p.y < -66 || over > 0 && p.z > over) return onCloth(joints, body, t)
  }
  return 1
}

/** Back along the arm to where its round start hides in the blue of the coat.
 * Starting over the vest or a lapel would leave a stump there. */
function onCloth(joints: Joints, body: Trunk, from: number) {
  for (let t = from; t > 0; t -= .02) {
    const p = along(joints, t)
    if (Math.abs(p.x - body.place(0, p.y, 0).x) - sleeveRadius(t) > LAPELS - 10) return t
  }
  return 0
}

function legs(b: Brush, f: Frame, body: Trunk) {
  const p = f.pose
  const air = clamp(f.lift / 9)
  // Off the floor the feet trail: together on the way up, reaching on the way down.
  const falling = clamp(f.weight.y / 60, -1, 1)
  const both = ([-1, 1] as const).map((side) => {
    const back = side < 0 ? p.back : 0
    const raised = side < 0 ? p.lfoot : p.rfoot
    const ankle = point(side * (15 * p.stance + air * 4) - back * 9, -11 - raised + air * (2 + falling * 2) - back * 4, -back * 24)
    return { side, back, hip: body.hips(side * 13.5, 3, 0), ankle, droop: air * .55 + raised * .04 + back * .2 }
  }).sort((a, z) => z.back - a.back)
  trousers(b, both, (x, y) => body.hips(x, y, 0))
}

function tail(b: Brush, f: Frame, body: Trunk) {
  const wag = f.still ? 0 : Math.sin(f.t * 13) * .32 * clamp(f.pose.joy - .2) + f.breath * .05
  const swing = wag + clamp(f.weight.x * -.004 + f.weight.y * .003, -.6, .6)
  // Bends from the root, the tip swinging further than the middle.
  const swung = (x: number, y: number, turn: number): Point =>
    body.hips(x * Math.cos(turn) - y * Math.sin(turn) - 6, x * Math.sin(turn) + y * Math.cos(turn) - 9, -24)
  const joints: Joints = [swung(0, 0, 0), swung(-39, 13, swing * .5), swung(-46, -19, swing)]
  const thick = (t: number) => 5.5 + 10.5 * Math.sin(Math.PI * Math.min(1, t * .8 + .12))
  solid(b, tube(joints, thick), C.fur, C.furDark, 1.5, 3)
  solid(b, tube(joints, thick, .7), C.furLight, C.fur, 1.5, 3)
}
