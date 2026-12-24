// Butler the badger, drawn back to front from one Frame.
import { Brush, COLORS as C } from './brush'
import { effects } from './effects'
import { head } from './head'
import { clamp } from './pose'
import type { Frame } from './rig'
import { drawTool } from './tools'

/** The square of drawing units each view shows: left, top, size. */
export const VIEWS = { full: [-102, -197, 204], bust: [-72, -174, 144] } as const
export type View = keyof typeof VIEWS

const BODY = 'M0-82C24-82 32-70 36-52 42-32 43-18 31-13 14-8-14-8-31-13-43-18-42-30-36-52-32-70-24-82 0-82Z'
const RAISED = -98 // hands above this line are held up, palms to the learner

export function paintButler(c: CanvasRenderingContext2D, size: number, view: View, f: Frame) {
  const [left, top, span] = VIEWS[view]
  const b = new Brush(c)
  c.save()
  c.scale(size / span, size / span)
  c.translate(-left, -top)
  const p = f.pose
  let lift = f.lift
  if (view === 'bust') { // small and still: raised hands and jumps stay in frame, no breathing
    f.breath = 0
    p.lx = Math.max(p.lx, -60)
    p.rx = Math.min(p.rx, 60)
    lift *= .3
  }
  if (view === 'full') b.oval(0, 0, 41 - lift * .75, 4.6 - lift * .06, '#2a274024')
  effects(b, f)
  c.translate(0, -lift)
  tail(b, f)
  legs(b, f)
  // Everything above the hips squashes toward the floor and stretches back.
  c.scale(1 + p.squash, 1 - p.squash)
  c.rotate(p.lean)
  coatTails(b, f)
  // A raised arm goes behind the head, a working one in front of it.
  const leftHand = { x: p.lx, y: p.ly, side: -1 }, right = { x: p.rx, y: p.ry, side: 1 }
  const hands = [leftHand, right]
  const up = hands.filter(h => h.y < RAISED), low = hands.filter(h => h.y >= RAISED)
  for (const h of up) sleeve(b, h)
  body(b, f)
  for (const h of up) paw(b, h)
  // The chin's shadow keeps the head in front of the coat.
  b.within(BODY, () => b.oval(p.headX, -68 + p.headY, 48, 13, '#1b2c4e30'))
  bowTie(b, f)
  head(b, f)
  for (const h of low) sleeve(b, h)
  drawTool(b, f.tool, p, f.t, f.grip)
  for (const h of low) paw(b, h)
  c.restore()
}

function legs(b: Brush, f: Frame) {
  const tuck = f.lift / 14
  b.both((side) => {
    b.box(7, -26, 17, 22 - tuck * 3, 6, C.trousers)
    b.at(16, -tuck * 2, tuck * (.26 + side * .06), () => {
      b.path('M-12-3C-13-11-7-15 1-15 11-15 18-9 18-3 18 0 16 0 14 0H-9Q-12 0-12-3Z', C.shoe)
    })
  })
}

function tail(b: Brush, f: Frame) {
  const wag = f.still ? 0 : Math.sin(f.t * 13) * .3 * clamp(f.pose.joy) + f.breath * .05
  const swing = clamp(f.weight.x * -.004 + f.weight.y * .003, -.6, .6)
  b.at(-27 - f.pose.lean * 20, -22, wag + swing, () => {
    b.path('M8 8C-8 17-31 13-38-3-43-16-36-28-24-27-14-26-12-17-2-13Z', C.fur)
    b.path('M-24-27C-36-28-43-16-38-3-36 1-33 5-29 7-31-2-27-13-15-21-17-25-20-27-24-27Z', C.furLight)
  })
}

function coatTails(b: Brush, f: Frame) {
  const flare = clamp(f.weight.y * -.0035, -.12, .45)
  b.both(side => b.at(20, -30, -flare + clamp(f.weight.x * side * .002, -.2, .2), () => {
    b.path('M-12-10H18C22 6 22 18 17 27 14 29 10 27 7 23Z', C.coatDark)
  }))
}

function body(b: Brush, f: Frame) {
  const chest = 1 + f.breath * .013
  b.at(0, -10, 0, () => {
    b.c.translate(0, 10)
    b.path(BODY, C.coat)
    b.within(BODY, () => {
      b.path('M-24-86C-31-56-23-30 0-15 23-30 31-56 24-86Z', C.coatDark) // lapels
      b.path('M-18-86C-23-58-17-34 0-23 17-34 23-58 18-86Z', C.vest)
      b.path('M18-86C23-58 17-34 0-23 6-40 8-62 6-86Z', C.vestDark)
      b.path('M-15-86Q-11-62 0-48 11-62 15-86Z', C.shirt)
    })
    b.oval(0, -39, 2.5, 2.5, C.ink)
    b.oval(0, -30.5, 2.5, 2.5, C.ink)
  }, chest, 1 + f.breath * .008)
}

function bowTie(b: Brush, f: Frame) {
  const flap = clamp(f.trail.y * .003, -.3, .3)
  b.at(f.pose.headX * .25, -59 + f.pose.headY * .15, clamp(f.trail.x * .003, -.3, .3), () => {
    b.both(() => b.at(0, 0, flap, () => {
      b.path('M2-3C9-10 17-12 21-9 24-5 24 5 21 9 17 12 9 10 2 3Z', C.tie)
      b.path('M3 0C10-1 15 1 18 5 13 7 8 5 3 3Z', C.tieDark)
    }))
    b.box(-5.5, -6, 11, 12, 4.5, C.tieDark)
  })
}

interface Hand { x: number; y: number; side: number }

function reach({ x, y, side }: Hand) {
  const sx = side * 29, sy = -61
  const dx = x - sx, dy = y - sy
  const far = Math.hypot(dx, dy) || 1
  // The shorter the reach, the more the elbow sticks out.
  const elbow = clamp(50 - far, 6, 25)
  const nx = -dy / far, ny = dx / far
  const out = Math.sign(nx * side) || 1
  const ex = sx + dx / 2 + nx * out * elbow, ey = sy + dy / 2 + Math.abs(ny * elbow) * .6
  // A long reach thins the sleeve, as rubber would.
  return { ex, ey, width: clamp(18.5 - (far - 40) * .04, 14, 18.5), d: `M${sx} ${sy}Q${ex} ${ey} ${x} ${y}` }
}

function sleeve(b: Brush, hand: Hand) {
  const { d, width } = reach(hand)
  // A shadow on the coat, none on the page behind him.
  b.within(BODY, () => b.at(hand.side * -2, 2.5, 0, () => b.line(d, C.coatDark, width + 1.5)))
  b.line(d, C.coat, width)
}

function paw(b: Brush, hand: Hand) {
  const { x, y, side } = hand
  const { ex, ey, width } = reach(hand)
  b.at(x, y, Math.atan2(y - ey, x - ex) + Math.PI / 2, () => {
    b.box(-width / 2 - 1.5, 3, width + 3, 7.5, 3.4, C.shirt)
    b.box(-width / 2 - 1.5, 8, width + 3, 2.5, 1.2, C.steelDark)
    b.oval(side * -8.6, -2, 5, 7.4, C.stripe, side * -.55)
    b.oval(0, -5, 11.4, 12, C.stripe)
    b.oval(side * -8.2, -2.6, 3.6, 5.8, C.paw, side * -.55)
    b.oval(0, -5.6, 10, 10.4, C.paw)
    if (y < RAISED) { // the palm
      b.oval(0, -2.5, 5, 4.2, C.pad)
      for (const toe of [-5.4, 0, 5.4]) b.oval(toe, -10 + Math.abs(toe) * .35, 2, 2.4, C.pad)
    } else b.line('M-3.4-15V-11.5M3.4-15V-11.5', C.stripe, 2)
  })
}
