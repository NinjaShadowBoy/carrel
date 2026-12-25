// What he holds. Things made to be read are solid and face him, not the
// learner; when he has something to show he turns them round (`pose.show`).
import { COLORS as C, type Brush } from './brush'
import { along, type Arm } from './limbs'
import { hand } from './hand'
import { clamp, pulse, ramp, type Pose, type Tool } from './pose'
import { point, rotate, type Point, type Turn } from './space'

interface Held { b: Brush; p: Pose; t: number; left: Arm; right: Arm }

/** A stiff sheet: `cover` is the side away from him, `page` the side he reads. */
function card(b: Brush, at: Point, turn: Turn, thick: number, edge: string, size: [number, number], cover: () => void, page: () => void) {
  const u = rotate(point(1, 0, 0), turn), v = rotate(point(0, 1, 0), turn), n = rotate(point(0, 0, 1), turn)
  const front = n.z >= 0 ? 1 : -1
  const lay = (x: number, y: number, draw: () => void) => {
    b.c.save()
    b.c.transform(u.x * front, u.y * front, v.x, v.y, x, y)
    draw()
    b.c.restore()
  }
  const [w, h] = size
  for (const depth of [1, .5]) lay(at.x - n.x * front * thick * depth, at.y - n.y * front * thick * depth, () => b.box(-w / 2, -h / 2, w, h, 4, edge))
  lay(at.x, at.y, front > 0 ? cover : page)
}

/** A board on his left arm: he works on it, then holds it up with both hands. */
function board(h: Held, colors: [face: string, edge: string], cover: () => void, page: () => void, pen: [string, string]) {
  const { b, p, left, right } = h
  const s = clamp(p.show)
  const l = left.joints[2], r = right.joints[2]
  const at = point((l.x + 19) * (1 - s) + (l.x + r.x) / 2 * s, (l.y - 9) * (1 - s) + ((l.y + r.y) / 2 - 7) * s, 0)
  const turn = { yaw: p.show * Math.PI, pitch: .5 * (1 - s), roll: -.07 * (1 - s) }
  const draw = () => card(b, at, turn, 2.5, colors[1], [47, 48],
    () => { b.box(-23.5, -24, 47, 48, 4.5, colors[0]); cover() },
    () => { b.box(-23.5, -24, 47, 48, 4.5, colors[0]); b.box(-20, -20.5, 40, 41, 2.5, C.paper); page() })
  if (s < .5) { // he holds it from below, fingers on the cover, and writes behind it
    hand(b, right)
    held(b, right, () => { b.box(-2.7, -27, 5.4, 30, 2.6, pen[0]); b.path('M-2.7 2h5.4L0 10z', pen[1]) }, .5)
    draw()
    hand(b, left, 'fingers')
  } else {
    hand(b, left, 'fingers')
    hand(b, right, 'fingers')
    draw()
    hand(b, left, 'thumb')
    hand(b, right, 'thumb')
  }
}

/** Draw at a hand's fingers, `turn` from upright. */
function held(b: Brush, { joints }: Arm, draw: () => void, turn = 0) {
  const end = joints[2], from = along(joints, .8), far = Math.hypot(end.x - from.x, end.y - from.y) || 1
  b.at(end.x + (end.x - from.x) / far * 12, end.y + (end.y - from.y) / far * 12, turn, draw)
}

/** A tick that jumps off the page while the page itself faces him. */
function pop(b: Brush, x: number, y: number, u: number) {
  if (u > 0 && u < 1) b.at(x, y - u * 13, 0, () => b.line('M-6 0-1.5 5 7-6', C.green, 4.2), pulse(u ** .7))
}

type Drawn = Exclude<Tool, 'none'>
/** Tools that place his hands themselves. */
const TWO_HANDED: Partial<Record<Drawn, (h: Held) => void>> = {
  pad(h) {
    const { b } = h
    board(h, [C.coatDark, C.coatDeep],
      () => {
        b.box(-13, -13, 26, 13, 2.5, C.paper)
        b.line('M-8-8.5H8M-8-4.5H3', C.line, 2)
        b.box(14, -24, 3.6, 48, 0, C.tie) // the elastic
      },
      () => {
        b.line('M-14-13H4', C.coat, 4)
        b.line('M-14-4H14M-14 4H11M-14 12H2', C.line, 3)
      }, [C.vest, C.ink])
  },

  exam(h) {
    const { b, t } = h
    if (h.p.show < .5) pop(b, 41, -70, (t % 1.2 - .55) / .6)
    board(h, ['#c98a4b', '#9c6530'],
      () => { b.box(-19, -19.5, 38, 39, 3, '#d99c5d'); b.box(-9, -28, 18, 8, 3, C.steel) },
      () => {
        b.box(-9, -28, 18, 8, 3, C.steel)
        for (let i = 0; i < 3; i++) { b.line(`M-14 ${i * 11 - 9}h14`, C.line, 3); b.at(10, i * 11 - 10, 0, () => b.line('M-5 0-1 4 6-5', C.green, 3.6)) }
      }, [C.tie, C.tieDark])
  },

  calendar(h) {
    const { b, t } = h
    if (h.p.show < .5) pop(b, 41, -70, (t % 1.1 - .55) / .55)
    const rings = () => { for (const x of [-11, 0, 11]) b.box(x - 1.7, -28, 3.4, 9, 1.7, C.steelDark) }
    board(h, [C.tie, C.tieDark],
      () => { b.box(-13, -9, 26, 20, 4, C.tieDark); b.oval(0, 1, 6, 6, C.vest); rings() },
      () => {
        b.box(-20, -20.5, 40, 10, 2.5, C.tie)
        rings()
        for (let i = 0; i < 8; i++) {
          const x = (i % 4) * 9.4 - 14, y = Math.floor(i / 4) * 12 - 1
          b.box(x - 3.6, y - 4, 7.4, 8, 2, i < 6 ? C.green : i === 7 ? C.vest : C.paperDark)
        }
      }, [C.coat, C.ink])
  },

  book(h) {
    const { b, p, t, left, right } = h
    const l = left.joints[2], r = right.joints[2], s = clamp(p.show)
    const spine = point(0, (l.y + r.y) / 2 - 8, 0)
    const w = 29, open = .5
    const halves = ([-1, 1] as const).map((side) => {
      // Each half swings from the spine; turned round, the pages face the learner.
      const turn = { yaw: p.show * Math.PI + side * open * (1 - s * .5), pitch: .42 * (1 - s) }
      const mid = rotate(point(side * w / 2, 0, 0), turn)
      return { side, turn, at: point(spine.x + mid.x, spine.y + mid.y, mid.z) }
    }).sort((a, z) => a.at.z - z.at.z)
    const pages = () => {
      if (s > .5) return
      // The top of the pages, and one of them turning, show above the covers.
      for (const { at, turn } of halves) card(b, point(at.x, at.y - 3, 0), turn, 1, C.paperDark, [w - 2, 42], () => b.box(-w / 2 + 1, -21, w - 2, 42, 2, C.paper), () => {})
      const u = (t % 3.9 - 3.4) / .5
      if (u > 0 && u < 1) b.path(`M0 ${spine.y - 20}L${Math.cos(u * Math.PI) * 26} ${spine.y - 27 - pulse(u) * 9}V${spine.y}H0Z`, '#ffffff')
    }
    const covers = () => {
      for (const { side, at, turn } of halves) card(b, at, turn, 1.5, C.tieDark, [w, 42],
        () => {
          b.box(-w / 2, -21, w, 42, 3, C.tie)
          if (side > 0) { b.box(-8.5, -13, 18, 11, 2, C.vest); b.line('M-4-7.5H5', C.tieDark, 2) }
          b.box(side > 0 ? -w / 2 : w / 2 - 3.5, -21, 3.5, 42, 0, C.tieDark)
        },
        () => {
          b.box(-w / 2, -21, w, 42, 3, C.tie)
          b.box(-w / 2 + 1, -18.5, w - 2, 37, 2, C.paper)
          // Seen from the front, his left page is on the learner's right.
          if (side > 0) b.line('M-9-11H9M-9-4H9M-9 3H6M-9 10H8', C.line, 2.4)
          else { b.oval(0, -5, 8, 8, C.vest); b.line('M-9 8H9M-9 14H3', C.line, 2.4) }
        })
    }
    if (s < .5) { pages(); covers(); hand(b, left, 'fingers'); hand(b, right, 'fingers') }
    else { hand(b, left, 'fingers'); hand(b, right, 'fingers'); covers(); hand(b, left, 'thumb'); hand(b, right, 'thumb') }
  },

  papers({ b, t, left, right }) {
    const l = left.joints[2], r = right.joints[2]
    const u = (t % 1.4) / 1.4, n = Math.floor(t / 1.4)
    const tabs = [C.tie, C.vest, C.green]
    const sheet = (color: string, paper: string) => { b.box(-13, -17, 26, 33, 3, C.line); b.box(-13, -17, 25, 32, 3, paper); b.box(-13, -17, 26, 8, 3, color) }
    if (u >= .5 && u < .8) { // dropping into the box
      const fall = (u - .5) / .3
      b.at(53, -62 + fall * fall * 40, .3 * (1 - fall), () => sheet(tabs[n % 3]!, C.paper), .8)
    }
    b.path('M36-3 33-25H71L68-3Q68 0 65 0H39Q36 0 36-3Z', C.vestDark)
    b.box(31, -29, 42, 8, 3, C.vest)
    b.at(l.x + 12, l.y - 9, -.1, () => {
      for (let i = 2; i >= 0; i--) b.at(i * 2.5, -i * 2.5, i * .05, () => sheet(tabs[(n + i + 1) % 3]!, i ? C.paperDark : C.paper))
    })
    if (u < .5) b.at(r.x - 3, r.y - 9, u * .5, () => sheet(tabs[n % 3]!, C.paper))
    hand(b, left, 'fingers')
    hand(b, right, u < .5 ? 'fingers' : 'all')
  },

  watch({ b, p, right }) {
    const end = right.joints[2]
    hand(b, right)
    b.at(end.x - 9, end.y - 17, 0, () => {
      const turn = { yaw: p.show * Math.PI, pitch: .3 * (1 - clamp(p.show)) }
      b.box(-2.5, -17, 5, 6, 2, C.brassDark)
      card(b, point(0, 0), turn, 2.5, C.brassDark, [0, 0],
        () => { b.oval(0, 0, 13, 13, C.brass); b.oval(0, 0, 9.5, 9.5, C.brassDark); b.oval(0, 0, 8.2, 8.2, C.brass); spark(b, 0, 0, 6, C.brassDark) },
        () => { b.oval(0, 0, 13, 13, C.brass); b.oval(0, 0, 10, 10, C.paper); b.line('M0-7V0L5 3', C.ink, 2.2); b.oval(0, 0, 1.6, 1.6, C.tie) })
    })
    hand(b, right, 'thumb')
  },
}

const ONE_HANDED: Partial<Record<Drawn, (h: { b: Brush; at: Point; t: number }) => void>> = {
  tray({ b, at, t }) {
    const open = ramp((t - .6) / .35)
    b.at(at.x, at.y - 13, 0, () => {
      if (open > 0) { // under the cloche: something for the learner
        b.at(0, -13, 0, () => {
          b.box(-9, -13, 18, 24, 2.5, C.paper)
          b.box(-9, -13, 18, 5, 2.5, C.tie)
          b.line('M-4-3h8M-4 3h5', C.line, 2.2)
        }, .6 + open * .4)
        for (const [x, y, d] of [[-19, -26, 0], [18, -31, .5], [1, -40, 1]] as const) spark(b, x, y, 6 * open * (.65 + .35 * Math.sin(t * 5 + d * 4)))
      }
      b.at(23, -3 - open * 2, open * 1.05, () => {
        b.path('M-43 0A20 20 0 0 1-3 0Z', C.steel)
        b.path('M-15-17A20 20 0 0 1-3 0H-13Q-11-9-15-17Z', C.steelDark)
        b.oval(-23, -21, 3.4, 3.4, C.brass)
      })
      b.oval(0, 0, 27, 4, C.steelDark)
      b.oval(0, -1.5, 27, 3.6, C.steel)
    })
  },

  /** A cup of tea, for the harder moments. */
  tea({ b, at, t }) {
    b.at(at.x - 1, at.y - 14, 0, () => {
      for (let i = 0; i < 2; i++) {
        const u = (t * .45 + i / 2) % 1, x = i * 9 - 5
        b.c.globalAlpha *= pulse(u) * .8
        b.line(`M${x} ${-24 - u * 16}q${5 * Math.sin(t * 2 + i)}-5 0-10t0-9`, C.furLight, 3.4)
        b.c.globalAlpha = 1
      }
      b.line('M13-15Q24-17 22-9 20-3 11-4', C.tie, 4)
      b.path('M-16-20H16Q16 0 6 2H-6Q-16 0-16-20Z', C.tie)
      b.path('M16-20Q16 0 6 2H0Q9-3 9-20Z', C.tieDark)
      b.oval(0, -20, 16, 4, C.paper)
      b.oval(0, -19.4, 13, 2.8, C.tea)
      b.path('M0-5C-9-11-5-16 0-12 5-16 9-11 0-5Z', C.paper)
      b.oval(0, 3, 22, 3.8, C.steelDark)
      b.oval(0, 2, 22, 3.3, C.paper)
    })
  },
}

export function spark(b: Brush, x: number, y: number, r: number, color = C.brass) {
  if (r > .2) b.at(x, y, 0, () => b.path('M0-1Q.12-.12 1 0 .12.12 0 1-.12.12-1 0-.12-.12 0-1Z', color), r)
}

export function heart(b: Brush, x: number, y: number, r: number, turn = 0) {
  if (r > .2) b.at(x, y, turn, () => b.path('M0 1C-1.5 .1-1.1-.9-.5-.9-.2-.9 0-.7 0-.5 0-.7 .2-.9 .5-.9 1.1-.9 1.5 .1 0 1Z', C.tie), r)
}

export function note(b: Brush, x: number, y: number, r: number, turn = 0) {
  if (r > .05) b.at(x, y, turn, () => {
    b.oval(-3, 6, 4, 3.2, C.furDark, -.3)
    b.line('M.2 5V-8Q6-7 6-1', C.furDark, 2.4)
  }, r)
}

/** Draws his hands, and between their fingers and thumbs whatever they hold. */
export function handsWith(b: Brush, tool: Tool, p: Pose, t: number, grip: number, left: Arm, right: Arm) {
  const two = tool !== 'none' && TWO_HANDED[tool], one = tool !== 'none' && ONE_HANDED[tool]
  if (two && grip > .5) { // his hands are already closing on it: pop it in at full size
    const pivot = tool === 'watch' ? right.joints[2] : point(0, left.joints[2].y)
    if (tool === 'watch') hand(b, left)
    b.at(pivot.x, pivot.y, 0, () => b.at(-pivot.x, -pivot.y, 0, () => two({ b, p, t, left, right })), .4 + .6 * ramp((grip - .5) * 2))
    return
  }
  hand(b, left)
  if (one && grip > .02) {
    const at = right.joints[2]
    b.at(at.x, at.y, 0, () => b.at(-at.x, -at.y, 0, () => one({ b, at, t })), grip)
  }
  hand(b, right)
}
