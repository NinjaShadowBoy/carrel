// Butler's head. The face is layered by depth: when he turns, the nose travels
// far, the eyes less, and the ears go the other way.
import { COLORS as C, type Brush } from './brush'
import { clamp, type Pose } from './pose'
import type { Frame } from './rig'

/** Middle of the head, above the floor. */
export const HEAD_Y = -108
const EYE = { x: 22.5, y: -4 }

const SKULL = 'M0-50C33-50 53-33 57-9 58 0 62 6 68 11 70 16 65 20 60 20.5 60 26 56 31 50 31.5 40 43 21 47 0 47-21 47-40 43-50 31.5-56 31-60 26-60 20.5-65 20-70 16-68 11-62 6-58 0-57-9-53-33-33-50 0-50Z'
const FACE = 'M0-46C26-46 45-35 48-10 49 3 53 9 54 16 50 32 26 42 0 42-26 42-50 32-54 16-53 9-49 3-48-10-45-35-26-46 0-46Z'
const STRIPE = 'M10-56C14-36 5-20 5-3 5 12 13 21 23 21 34 21 40 9 40-5 40-22 35-38 27-56Z'

export function head(b: Brush, f: Frame) {
  const p = f.pose
  // He nods from the chin.
  b.at(p.headX, HEAD_Y + 40 + p.headY - f.breath * 1.1, p.headRoll, () => {
    b.c.translate(0, -40)
    ears(b, f)
    tuft(b, f)
    b.path(SKULL, C.fur)
    b.within(SKULL, () => {
      const at = layer(b, p)
      at(2, () => b.path(FACE, C.face))
      b.c.save()
      b.c.translate(p.turn * 2, p.pitch * 1.24)
      b.c.clip(new Path2D(FACE))
      b.c.translate(p.turn * 3, p.pitch * 1.5)
      b.both(() => b.path(STRIPE, C.stripe))
      b.c.restore()
      const glow = .75 + clamp(p.joy + p.pupil * .5) * .35
      at(5, () => b.both(() => b.oval(45, 20, 7.5 * glow, 5 * glow, C.blush)))
    })
    const at = layer(b, p)
    at(6, () => {
      b.both(side => brow(b, p, side))
      b.both(side => eye(b, p, side))
    })
    at(9, () => b.oval(0, 24, 22, 13.5, C.muzzle))
    at(10, () => mouth(b, p, f))
    if (p.glasses > .03) at(8, () => glasses(b, p.glasses))
    at(13, () => nose(b, p))
    if (f.tool === 'lens' && f.grip > .03) at(7, () => lens(b, p, f.grip))
  })
}

const layer = (b: Brush, p: Pose) => (depth: number, draw: () => void) =>
  b.at(p.turn * depth, p.pitch * depth * .62, 0, draw)

function ears(b: Brush, f: Frame) {
  const p = f.pose
  const lag = clamp(f.trail.y * .0035, -.5, .5), blown = clamp(f.trail.x * .003, -.35, .35)
  b.both(side => b.at(37 - p.turn * side * 4, -35 - p.pitch * 3, .55 - p.ears * .28 + lag - blown * side, () => {
    b.oval(0, -9, 14, 15.5, C.stripe)
    b.oval(p.turn * side * 1.5, -7.5, 7.5, 9, C.pad)
  }, 1, 1 + p.ears * .08))
}

function tuft(b: Brush, f: Frame) {
  b.at(-f.pose.turn * 2, -45, clamp(-f.trail.x * .006, -.6, .6) + f.breath * .03, () => {
    b.path('M-10 4C-16-6-12-14-5-17-6-11-4-9-1-8 0-17 7-21 14-20 9-15 11-7 9 4Z', C.fur)
  }, 1, 1 - clamp(f.trail.y * .002, -.25, .25))
}

function brow(b: Brush, p: Pose, side: number) {
  // The brow on the far side travels a touch less, which keeps them alive.
  b.at(EYE.x + 1, EYE.y - 22.5 - p.browY * 5 + Math.max(0, -p.brow) * 3.5 + side * p.browY * .5, p.brow * .42, () => {
    b.line('M-7.5 1.2Q0-3.4 7.5 1.2', C.furLight, 4.4)
  })
}

export function eye(b: Brush, p: Pose, side: number, scale = 1) {
  const near = 1 - Math.max(0, p.turn * side) * .13
  const wide = 1 + Math.max(0, -p.pupil) * .1
  b.at(EYE.x, EYE.y, 0, () => {
    if (p.joy > .86) return b.line('M-10 4.5Q0-13 10 4.5', C.muzzle, 5.4)
    if (p.lid > .9) return b.line('M-9.5 1Q0 8.5 9.5 1', C.furLight, 4.2)
    const { c } = b
    b.oval(0, 0, 14, 16.5, C.muzzle)
    c.save()
    c.beginPath()
    c.ellipse(0, 0, 14.4, 16.9, 0, 0, 2 * Math.PI)
    c.clip()
    const x = p.lookX * side * 4.6, y = p.lookY * 5.5 - p.joy * 3
    const size = 1 + p.pupil * .16
    b.at(x, y, 0, () => {
      b.oval(0, 0, 9.6, 11.6, C.ink)
      b.oval(side * 3.2, -4.4, 3.9, 4.2, C.muzzle)
      b.oval(side * -3.4, 4.8, 1.9, 1.9, C.muzzle)
    }, size)
    // Lids carry the feeling: a worried one falls outward, a keen one inward.
    const drop = -36 + clamp(p.lid) * 33 + Math.abs(p.brow) * 4
    b.at(0, drop, p.brow * .3, () => b.oval(0, 0, 30, 19, C.lid))
    b.oval(0, 38 - p.joy * 28, 24, 20, C.stripe)
    c.restore()
  }, scale * near * wide, scale * wide)
}

function nose(b: Brush, p: Pose) {
  b.at(0, 10.5, 0, () => {
    b.path('M0 9C-7 9-13 2-10.5-3.5-8-8 8-8 10.5-3.5 13 2 7 9 0 9Z', C.ink)
    b.oval(-3.6 + p.turn * 2, -3.4, 3.6, 1.8, '#7f7aa6', -.15)
  })
}

function mouth(b: Brush, p: Pose, f: Frame) {
  const w = (11 + p.smile * 3) * (1 - p.round * .55), curl = p.smile * 7
  const y = 24
  if (p.gape > .06) {
    const deep = p.gape * 13, top = y + p.round * -1
    const d = `M${-w} ${top}Q0 ${top + curl * .55 * (1 - p.round) - p.round * 5} ${w} ${top}C${w + 1} ${top + deep * .75} ${w * .6} ${top + deep + 3} 0 ${top + deep + 3}S${-w - 1} ${top + deep * .75} ${-w} ${top}Z`
    b.path(d, C.mouth)
    b.within(d, () => b.oval(0, top + deep + 4, w * .75, 3 + deep * .32, C.tongue))
    return
  }
  b.line(`M0 19V${y}M${-w} ${y}Q${-w / 2} ${y + 1 + curl} 0 ${y} ${w / 2} ${y + 1 + curl} ${w} ${y}`, C.ink, 3)
  // The tip of the tongue comes out when he concentrates on writing.
  if (f.act === 'write') b.at(7, y + 3, -.3, () => b.oval(0, 2, 3.8, 4.4, C.tongue))
}

function glasses(b: Brush, on: number) {
  b.at(0, -28 * (1 - on), 0, () => {
    b.both(() => b.line('M9 5A14 14 0 0 0 37 5ZM37 5 46 1', C.brass, 3.2))
    b.line('M-9 5Q0 0 9 5', C.brass, 3.2)
  })
}

function lens(b: Brush, p: Pose, grip: number) {
  b.at(EYE.x + 1, EYE.y, 0, () => {
    b.line('M15 18 23 31', C.tieDark, 8)
    b.oval(0, 0, 25, 25, C.brass)
    b.oval(0, 0, 20.5, 20.5, '#d8f1fb')
    b.at(-EYE.x * 1.25, -EYE.y * 1.25, 0, () => eye(b, { ...p, lid: p.lid * .5, turn: 0 }, 1, 1.25))
    b.line('M-14-9Q-11-14-6-16', C.muzzle, 3)
  }, grip)
}
