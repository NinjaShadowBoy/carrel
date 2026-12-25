// Butler's head. The face is layered by depth: when he turns, the nose travels
// far, the eyes less, and the ears go the other way.
import { COLORS as C, type Brush } from './brush'
import { clamp, type Pose } from './pose'
import type { Frame } from './rig'
import { decal, nearness, point, rotate, wrap, type Point, type Turn } from './space'

/** Middle of the head, above the floor. */
export const HEAD_Y = -117
const EYE = { x: 22.5, y: -4 }

const SKULL = 'M0-50C33-50 53-33 57-9 58 0 62 6 68 11 70 16 65 20 60 20.5 60 26 56 31 50 31.5 40 43 21 47 0 47-21 47-40 43-50 31.5-56 31-60 26-60 20.5-65 20-70 16-68 11-62 6-58 0-57-9-53-33-33-50 0-50Z'
// Above the forehead, y runs on along the curve of the crown.
const FACE = 'M0-57C14-57 26-55 36-47C46-40 50-28 48-10C47-1 54 7 54 16C54 32 26 42 0 42C-26 42-54 32-54 16C-54 7-47-1-48-10C-50-28-46-40-36-47C-26-55-14-57 0-57Z'
const STRIPE = 'M7-72C9-64 10.5-56 10.5-46C10.5-36 9-28 7-20 5-14 5-9 5-3 5 12 13 21 23 21 34 21 40 9 40-5 40-16 38-26 35-36C33-46 31-58 29-72Z'

const BROW_LINE = 30
const CROWN = { y: -14, high: 38, deep: 44.2, start: .434 }

/** The front of the head as a surface: a face, then a round crown up to the
 * edge of what can be seen. That edge moves back when he looks down. */
export function surface(turn: Turn, out = 0) {
  const horizon = Math.PI / 2 + Math.atan(CROWN.deep / CROWN.high * Math.tan(turn.pitch))
  return (x: number, y: number) => {
    const u = Math.min(1, Math.abs(x) / 62), v = Math.min(1, Math.abs(Math.max(y, -BROW_LINE)) / 52)
    const z = 45 * Math.max(0, 1 - u ** 2.6 - v ** 2.6) ** .42
    const over = -BROW_LINE - y
    if (over <= 0) return rotate(point(x, y, z + out), turn)
    const angle = Math.min(horizon, CROWN.start + over / 41 + .028 * (1 - Math.exp(-over / 6))) // sets off as steeply as the brow
    const narrow = 1 - (1 - (1 - u ** 2.6) ** .42) * Math.min(1, over / 30)
    return rotate(point(x, CROWN.y - CROWN.high * Math.sin(angle) * narrow, z * Math.cos(angle) / Math.cos(CROWN.start) + out), turn)
  }
}

const facing = (p: Pose): Turn => ({ yaw: p.turn * .6, pitch: p.pitch * .42 + p.bend * .5 })

/** The end of the magnifying glass's handle, from the middle of its lens. */
const HANDLE = { x: 25, y: 33 }

/** Where his hand has to be to hold the glass in front of his eye. */
export function lensHandle(p: Pose, chin: Point): Point {
  const eyeAt = surface(facing(p), 3)(EYE.x, EYE.y), roll = p.headRoll + p.lean * .3
  // The hand closes around the handle a little further along its fingers.
  const x = eyeAt.x + HANDLE.x + 4, y = eyeAt.y + HANDLE.y + 6 - 40
  return point(chin.x + p.headX + x * Math.cos(roll) - y * Math.sin(roll), chin.y + p.headY + x * Math.sin(roll) + y * Math.cos(roll), 40)
}

export function head(b: Brush, f: Frame, chin: Point) {
  const p = f.pose
  const turn = facing(p)
  const face = surface(turn), snout = surface(turn, 9), tip = surface(turn, 17), front = surface(turn, 3)
  const on = (place: typeof face, x: number, y: number, draw: () => void) => decal(b.c, place, x, y, draw)
  b.at(chin.x + p.headX, chin.y + p.headY - f.breath * 1.1, p.headRoll + p.lean * .3, () => {
    b.c.translate(0, -40)
    const top = [-1, 1].map(side => ({ side: side as 1 | -1, at: rotate(point(side * 38, -36, -6), turn) }))
    for (const e of top) ear(b, f, e.side, e.at)
    b.path(SKULL, C.fur)
    // Rooted behind the hairline, so the face is always painted over its foot.
    tuft(b, f, face(0, -70))
    b.within(SKULL, () => {
      b.c.fillStyle = C.face
      b.c.fill(wrap(FACE, face))
      b.c.save()
      b.c.clip(wrap(FACE, face))
      b.c.fillStyle = C.stripe
      b.both(side => b.c.fill(wrap(STRIPE, (x, y) => { const q = face(x * side, y); return point(q.x * side, q.y, q.z) })))
      b.c.restore()
      const glow = .75 + clamp(p.joy + p.pupil * .5) * .35
      for (const side of [-1, 1]) on(face, side * 44, 19, () => b.oval(0, 0, 7.5 * glow, 5 * glow, C.blush))
      // Light falls from the upper left, whichever way he looks.
      b.c.fillStyle = '#2b235016'
      const shade = new Path2D('M-90-90H90V90H-90Z')
      shade.ellipse(-9, -10, 64, 55, 0, 0, 2 * Math.PI)
      b.c.fill(shade, 'evenodd')
    })
    for (const side of [-1, 1] as const) {
      on(front, side * (EYE.x + 1), EYE.y - 22, () => b.at(0, 0, 0, () => brow(b, p, side), side, 1))
      on(front, side * EYE.x, EYE.y, () => b.at(0, 0, 0, () => eye(b, p, side), side, 1))
    }
    on(snout, 0, 24, () => b.oval(0, 0, 22.5, 13.8, C.muzzle))
    on(snout, 0, 24, () => b.at(0, -24, 0, () => mouth(b, p, f)))
    if (p.glasses > .03) on(tip, 0, 0, () => glasses(b, p.glasses))
    on(tip, 0, 10.5, () => nose(b))
    if (f.tool === 'lens' && f.grip > .03) { const at = front(EYE.x, EYE.y); b.at(at.x, at.y, 0, () => lens(b, p, f.grip)) }
  }, nearness(chin.z))
}

function ear(b: Brush, f: Frame, side: 1 | -1, at: Point) {
  const p = f.pose
  const lag = clamp(f.trail.y * .0035, -.5, .5), blown = clamp(f.trail.x * .003, -.35, .35)
  // Seen from its side, an ear is thin, and its inside turns away.
  const facing = Math.cos(p.turn * .6 - side * .35)
  b.at(at.x, at.y - Math.max(0, at.z) * .3, 0, () => b.at(0, 0, .5 - p.ears * .28 + lag - blown * side, () => {
    b.oval(0, -9, 14 * (.62 + .4 * facing), 15.5, C.stripe)
    b.oval(p.turn * side * 3, -7.5, 8 * facing, 9, C.pad)
  }, 1, 1 + p.ears * .08), side, 1)
}

function tuft(b: Brush, f: Frame, at: Point) {
  b.at(at.x, at.y + 1, clamp(-f.trail.x * .006, -.6, .6) + f.breath * .03 + f.pose.turn * .12, () => {
    b.path('M-10 4C-16-6-12-14-5-17-6-11-4-9-1-8 0-17 7-21 14-20 9-15 11-7 9 4C5 9-6 9-10 4Z', C.fur)
  }, 1, 1 - clamp(f.trail.y * .002, -.25, .25))
}

function brow(b: Brush, p: Pose, side: number) {
  // The brow on the far side travels a touch less, which keeps them alive.
  b.at(0, -.5 - p.browY * 5 + Math.max(0, -p.brow) * 3.5 + side * p.browY * .5, p.brow * .42, () => {
    b.line('M-7.5 1.2Q0-3.4 7.5 1.2', C.furLight, 4.4)
  })
}

function eye(b: Brush, p: Pose, side: number, scale = 1) {
  const wide = 1 + Math.max(0, -p.pupil) * .1
  b.at(0, 0, 0, () => {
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
  }, scale * wide, scale * wide)
}

function nose(b: Brush) {
    b.path('M0 9C-7 9-13 2-10.5-3.5-8-8 8-8 10.5-3.5 13 2 7 9 0 9Z', C.ink)
    b.oval(-3.6, -3.4, 3.6, 1.8, '#7f7aa6', -.15)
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
  if (f.act === 'write' && p.show < .3) b.at(7, y + 3, -.3, () => b.oval(0, 2, 3.8, 4.4, C.tongue))
}

function glasses(b: Brush, on: number) {
  b.at(0, -28 * (1 - on), 0, () => {
    b.both(() => b.line('M9 5A14 14 0 0 0 37 5ZM37 5 46 1', C.brass, 3.2))
    b.line('M-9 5Q0 0 9 5', C.brass, 3.2)
  })
}

function lens(b: Brush, p: Pose, grip: number) {
  b.at(0, 0, 0, () => {
    b.line(`M14 17 ${HANDLE.x} ${HANDLE.y}`, C.tieDark, 8)
    b.oval(0, 0, 25, 25, C.brass)
    b.oval(0, 0, 20.5, 20.5, '#d8f1fb')
    eye(b, { ...p, lid: p.lid * .5 }, 1, 1.25)
    b.line('M-14-9Q-11-14-6-16', C.muzzle, 3)
  }, grip)
}
