// Butler the badger, drawn back to front from one Frame.
import { Brush, COLORS as C } from './brush'
import { clamp, pulse, type Pose } from './pose'
import type { Frame } from './rig'
import { drawTool, spark } from './tools'

/** The square of drawing units each view shows: left, top, size. */
export const VIEWS = { full: [-99, -191, 198], bust: [-73, -176, 146] } as const
export type View = keyof typeof VIEWS

const EYE = { x: 24, y: -2 }
const HEAD_Y = -111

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
    p.lx = Math.max(p.lx, -62)
    p.rx = Math.min(p.rx, 62)
    lift *= .4
  }
  if (view === 'full') b.oval(0, 0, 40 - lift * .7, 4.5, '#2a274026')
  effects(b, f)
  c.translate(0, -lift)
  legs(b, f)
  // Everything above the hips squashes toward the floor and stretches back.
  c.scale(1 + p.squash, 1 - p.squash)
  c.rotate(p.lean)
  tail(b, f)
  body(b, f)
  // A raised arm goes behind the head, a working one in front of it.
  const raised = { left: p.ly < -98, right: p.ry < -98 }
  if (raised.left) arm(b, p.lx, p.ly, -1)
  if (raised.right) arm(b, p.rx, p.ry, 1)
  head(b, f)
  if (!raised.left) sleeve(b, p.lx, p.ly, -1)
  if (!raised.right) sleeve(b, p.rx, p.ry, 1)
  drawTool(b, f.tool, p, f.t, f.grip)
  if (!raised.left) glove(b, p.lx, p.ly, -1)
  if (!raised.right) glove(b, p.rx, p.ry, 1)
  c.restore()
}

function legs(b: Brush, f: Frame) {
  const tuck = f.lift / 13
  b.both((side) => {
    b.box(8, -26, 16, 22 - tuck * 3, 5, C.trousers)
    b.at(17, -tuck * 2, tuck * (.22 + side * .06), () => {
      b.path('M-11 0Q-12-13 0-13 15-13 17-3 17 0 14 0Z', C.shoe)
      b.oval(3, -9, 4.5, 1.8, C.shoeLight, .2)
    })
  })
}

function tail(b: Brush, f: Frame) {
  const wag = f.still ? 0 : Math.sin(f.t * 14) * .28 * f.pose.joy + f.breath * .03
  b.at(-28, -28, -.25 + wag, () => {
    b.path('M6 9Q-20 14-30-2-33-11-24-14-8-17 6-8Z', C.fur)
    b.path('M-13 9Q-22 7-27 2-15-2-19-15-14-15.500-8-14-2-3-13 9Z', C.furDark)
  })
}

function body(b: Brush, f: Frame) {
  const breath = f.breath * .8
  b.both(() => b.path('M12-34H36Q41-14 35-4 24-7 15-18Z', C.coatDark)) // coat tails
  b.path(`M0-78Q29-79 34-60 ${41 + breath}-36 36-22 22-14 0-14-22-14-36-22${-41 - breath}-36-34-60-29-79 0-78Z`, C.coat)
  // Waistcoat and shirt show through the open coat.
  b.path('M-19-78Q-24-48-13-22L0-13 13-22Q24-48 19-78Z', C.vest)
  b.path('M0-13 13-22Q24-48 19-78H7Q13-44 0-13Z', C.vestDark)
  b.path('M-15-78 0-46 15-78Z', C.face)
  b.oval(0, -37, 2.2, 2.2, C.ink)
  b.oval(0, -27, 2.2, 2.2, C.ink)
  b.both(() => b.path('M17-79Q28-78 31-68L21-52 23-46 14-34Q23-55 17-79Z', C.coatDark)) // lapels
  b.path('M-31-51h11l-1 6h-9Z', C.face)
}

function bowTie(b: Brush, f: Frame) {
  const sway = clamp(f.drag.x * .002, -.2, .2)
  b.at(0, -65, sway, () => {
    b.both(() => b.path('M2-2Q14-12 19-8 22 0 19 8 14 12 2 2Z', C.tie))
    b.both(() => b.path('M2 0Q12-1 15 6 12 8 2 2Z', C.tieDark))
    b.box(-4.5, -5, 9, 10, 3.5, C.tieDark)
  })
}

function armPath(x: number, y: number, side: number) {
  const sx = side * 31, sy = -62
  const dx = x - sx, dy = y - sy
  const far = Math.hypot(dx, dy) || 1
  // The shorter the reach, the more the elbow sticks out.
  const elbow = clamp(48 - far, 5, 26)
  const nx = -dy / far, ny = dx / far
  const out = Math.sign(nx * side) || 1
  const ex = sx + dx / 2 + nx * out * elbow, ey = sy + dy / 2 + Math.abs(ny * elbow) * .6
  return { ex, ey, d: `M${sx} ${sy}Q${ex} ${ey} ${x} ${y}` }
}

function sleeve(b: Brush, x: number, y: number, side: number) {
  b.line(armPath(x, y, side).d, C.coatDark, 17)
  b.line(armPath(x, y, side).d, C.coat, 13.5)
}

function glove(b: Brush, x: number, y: number, side: number) {
  const { ex, ey } = armPath(x, y, side)
  b.at(x, y, Math.atan2(y - ey, x - ex) + Math.PI / 2, () => {
    b.box(-8.5, 3, 17, 7, 3, C.face) // cuff
    b.box(-8.5, 7, 17, 3, 1.5, C.gloveDark)
    b.oval(side * -7.8, -2.6, 4.8, 7.3, C.gloveDark, side * -.5)
    b.oval(0, -4.6, 10.7, 11.6, C.gloveDark)
    b.oval(side * -7.6, -2.8, 3.4, 6, C.glove, side * -.5)
    b.oval(0, -5, 9.2, 10, C.glove)
  })
}

function arm(b: Brush, x: number, y: number, side: number) {
  sleeve(b, x, y, side)
  glove(b, x, y, side)
}

function head(b: Brush, f: Frame) {
  const p = f.pose
  // The chin rests on the bow tie, so he nods from the neck.
  b.at(p.headX, p.headY + f.breath * -.9, 0, () => bowTieBehind(b, f))
  b.at(p.headX, HEAD_Y + 40 + p.headY - f.breath * .9, p.headRoll, () => {
    b.c.translate(0, -40)
    ears(b, f)
    b.path('M0-47C32-47 48-31 51-7 52 2 60 5 66 13 60 19 55 19 51 21 42 38 24 43 0 43-24 43-42 38-51 21-55 19-60 19-66 13-60 5-52 2-51-7-48-31-32-47 0-47Z', C.fur)
    tuft(b, f)
    b.path('M0-43C29-43 43-28 45-6 46 4 51 9 55 14 48 15 47 17 45 21 36 34 21 39 0 39-21 39-36 34-45 21-47 17-48 15-55 14-51 9-46 4-45-6-43-28-29-43 0-43Z', C.face)
    // The badger's stripes hold the eyes.
    b.both(() => b.path('M11-43C14-26 7-10 9 5 12 20 29 20 36 8 43-5 42-25 36-32 29-39 21-43 11-43Z', C.stripe))
    face(b, f)
  })
}

function bowTieBehind(b: Brush, f: Frame) {
  b.at(-f.pose.headX * .7, -f.pose.headY * .7, 0, () => bowTie(b, f))
}

function ears(b: Brush, f: Frame) {
  const lag = clamp(f.drag.y * .003, -.35, .35), blown = clamp(f.drag.x * .002, -.25, .25)
  b.both(side => b.at(35, -34, .5 - f.pose.ears * .22 + lag - blown * side, () => {
    b.oval(0, -9, 12, 14, C.stripe)
    b.oval(0, -8, 6.5, 8.5, C.blush)
  }))
}

function tuft(b: Brush, f: Frame) {
  b.at(0, -44, clamp(-f.drag.x * .004, -.5, .5) + f.breath * .03, () => {
    b.path('M-7 4C-12-5-9-12-3-15-4-9-2-7 1-6 1-13 6-17 12-17 8-12 9-5 7 4Z', C.fur)
  })
}

function face(b: Brush, f: Frame) {
  const p = f.pose
  // Features slide over the head as he turns it.
  b.c.translate(p.lookX * 3, p.lookY * 2.5)
  b.both(() => b.oval(42, 19, 6.5, 4.2, C.blush))
  const magnify = f.tool === 'lens' ? f.grip : 0
  b.both(side => eye(b, p, side))
  if (p.glasses > .03) glasses(b, p.glasses)
  mouth(b, p, f)
  b.path('M0 21C-9 20-13 13-10 9-7 5 7 5 10 9 13 13 9 20 0 21Z', C.ink)
  b.oval(-3.5, 10.5, 3.2, 1.7, '#77739a', -.2)
  if (magnify > .03) lens(b, p, magnify)
}

function eye(b: Brush, p: Pose, side: number, scale = 1) {
  b.at(EYE.x, EYE.y, 0, () => {
    if (p.joy > .55) {
      b.line(`M-8.5 4Q0 ${-13 * p.joy} 8.5 4`, C.face, 5)
      return
    }
    const open = 1 - clamp(p.lid) * .97
    if (open < .16) {
      b.line('M-8 1Q0 7 8 1', C.face, 3.8)
      return
    }
    b.c.save()
    b.c.beginPath()
    b.c.ellipse(0, 0, 11, 13.5 * open, 0, 0, 2 * Math.PI)
    b.c.clip()
    b.oval(0, 0, 12, 14, C.face)
    const x = p.lookX * side * 3.6, y = p.lookY * 4.6
    b.oval(x, y, 7, 8.6, C.ink)
    b.oval(x + side * 2.6, y - 3.4, 2.9, 2.9, C.face)
    b.oval(x - side * 2.8, y + 3.6, 1.3, 1.3, C.face)
    // Lids do the talking: worried slants out, determined slants in.
    if (Math.abs(p.brow) > .04) {
      b.at(0, -14, p.brow * .42, () => b.box(-20, -14, 40, 13 + Math.abs(p.brow) * 5, 0, C.stripe))
    }
    b.c.restore()
  }, scale)
}

function glasses(b: Brush, on: number) {
  b.at(0, -26 * (1 - on), 0, () => {
    b.both(() => {
      b.line('M12 5A13 13 0 0 0 38 5Z', C.brass, 3)
      b.line('M38 5 46 2', C.brass, 2.6)
    })
    b.line('M-12 5Q0 0 12 5', C.brass, 3)
  })
}

function mouth(b: Brush, p: Pose, f: Frame) {
  const w = 9 + p.smile * 4, dip = p.smile * 7
  if (p.gape > .08) {
    const deep = 5 + p.gape * 8
    b.path(`M${-w} 25Q0 ${27 + dip * .4} ${w} 25Q${w * .8} ${25 + deep} 0 ${25 + deep}T${-w} 25Z`, C.mouth)
    b.oval(0, 23 + deep, w * .5, deep * .26, C.tongue)
    return
  }
  b.line(`M0 20V25M${-w} 25Q${-w / 2} ${26 + dip} 0 25 ${w / 2} ${26 + dip} ${w} 25`, C.ink, 2.8)
  // The tip of the tongue comes out when he concentrates on writing.
  if (f.act === 'write') b.oval(7, 29.5, 3.6, 4, C.tongue, -.3)
}

function lens(b: Brush, p: Pose, grip: number) {
  b.at(EYE.x + 1, EYE.y, 0, () => {
    b.line('M12 15 19 27', C.vestDark, 7)
    b.oval(0, 0, 22, 22, C.brass)
    b.oval(0, 0, 18, 18, '#d8f1fb')
    b.at(-EYE.x * 1.3, -EYE.y * 1.3, 0, () => eye(b, { ...p, lid: p.lid * .4 }, 1), 1.3)
    b.line('M-12-8Q-9-13-4-14', '#ffffff', 2.6)
  }, grip)
}

const CONFETTI = [C.vest, C.tie, C.green, C.coat]

function effects(b: Brush, f: Frame) {
  const { t } = f
  if (f.act === 'cheer') {
    for (let i = 0; i < 14; i++) {
      const side = i % 2 ? 1 : -1
      const u = f.still ? .4 : (t - .2 - (i % 5) * .05) / 1.5
      if (u <= 0 || u >= 1) continue
      const x = side * (48 + (i * 17 % 46) * Math.sqrt(u)), y = -120 - (30 + i * 7 % 28) * 4 * u * (1 - u) * 1.1 + u * u * 70
      if (i % 3) b.at(x, y, u * (6 + i) * side, () => b.box(-3, -2, 6, 4, 1, CONFETTI[i % 4]!), 1 - u * .6)
      else spark(b, x, y, 6.5 * pulse(u))
    }
  } else if (f.act === 'think') {
    for (let i = 0; i < 3; i++) {
      const up = f.still ? 0 : pulse((t % 1.5 - i * .2) / .6)
      b.oval(50 + i * 11, -152 - i * 5 - up * 4, 2.6 + i * .9 + up, 2.6 + i * .9 + up, C.furDark)
    }
  } else if (f.act === 'sleep') {
    for (let i = 0; i < 3; i++) {
      const u = f.still ? .3 + i * .25 : (t * .32 + i / 3) % 1
      b.at(40 + u * 24 + Math.sin(u * 7) * 3, -140 - u * 30, .15, () => {
        b.c.globalAlpha *= pulse(u)
        b.line('M-4-4H4L-4 4H4', C.furDark, 2.8)
      }, .6 + u * .7)
    }
  } else if (f.act === 'greet' && t > .9 && t < 2.9) {
    const s = 5 * pulse((t % .7) / .7)
    spark(b, 91, -170, s)
    spark(b, 58, -168, 5 - s, C.tie)
  }
}
