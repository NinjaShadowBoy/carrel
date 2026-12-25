// What he holds. Things made to be read are solid and face him, not the
// learner; when he has something to show he turns them round (`pose.show`).
import { COLORS as C, type Brush } from './brush'
import { BOX, filing, FILING, slot } from './acts'
import type { Arm } from './limbs'
import { hand, type Part } from './hand'
import { clamp, pulse, ramp, type Pose, type Tool } from './pose'
import { nearness, point, rotate, type Point, type Turn } from './space'

const HANG = 21 // from his wrist to the middle of a sheet he has by its top

interface Held {
  b: Brush
  p: Pose
  t: number
  left: Arm
  right: Arm
  /** Draws a hand at its own size, however far the tool has grown. */
  grasp: (arm: Arm, part?: Part) => void
}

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
  const { b, p, left, right, grasp } = h
  const s = clamp(p.show)
  const l = left.joints[2], r = right.joints[2]
  const at = point((l.x + 21) * (1 - s) + (l.x + r.x) / 2 * s, (l.y - 9) * (1 - s) + ((l.y + r.y) / 2 - 7) * s, 0)
  const turn = { yaw: p.show * Math.PI, pitch: .5 * (1 - s), roll: -.07 * (1 - s) }
  const draw = () => card(b, at, turn, 2.5, colors[1], [47, 48],
    () => { b.box(-23.5, -24, 47, 48, 4.5, colors[0]); cover() },
    () => { b.box(-23.5, -24, 47, 48, 4.5, colors[0]); b.box(-20, -20.5, 40, 41, 2.5, C.paper); page() })
  if (s < .5) { // he holds it from below, fingers on the cover, and writes behind it
    grasp(right)
    held(b, right, () => { b.box(-2.7, -19, 5.4, 22, 2.6, pen[0]); b.path('M-2.7 2h5.4L0 10z', pen[1]) }, .8)
    draw()
    grasp(left, 'fingers')
  } else {
    grasp(left)
    grasp(right)
    draw()
    grasp(left, 'front')
    grasp(right, 'front')
  }
}

/** Draw at a hand's fingers, `turn` from upright. */
function held(b: Brush, { joints, angle, wrist }: Arm, draw: () => void, turn = 0) {
  const end = joints[2], points = angle + wrist
  b.at(end.x + Math.sin(points) * 10, end.y - Math.cos(points) * 10, turn, draw)
}

/** A tick that jumps off the page while the page itself faces him. */
function pop(b: Brush, x: number, y: number, u: number) {
  if (u > 0 && u < 1) b.at(x, y - u * 13, 0, () => b.line('M-6 0-1.5 5 7-6', C.green, 4.2), pulse(u ** .7))
}

type Drawn = Exclude<Tool, 'none'>
/** Each tool draws his hands too, since some fingers go behind it. The lens is
 * part of the head, right in front of his eye. */
const HELD: Partial<Record<Drawn, (h: Held) => void>> = {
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
    const { b, p, t, left, right, grasp } = h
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
    if (s < .5) { pages(); covers(); grasp(left, 'fingers'); grasp(right, 'fingers') }
    else { grasp(left); grasp(right); covers(); grasp(left, 'front'); grasp(right, 'front') }
  },

  papers({ b, p, t, left, right, grasp }) {
    const l = left.joints[2], r = right.joints[2]
    const { n, v } = filing(t)
    const tabs = [C.tie, C.vest, C.green]
    const sheet = (kind: number) => {
      b.box(-12, -15, 25, 31, 3, C.line)
      b.box(-12, -15, 24, 30, 3, C.paper)
      b.box(-12, -15, 24, 8, 3, tabs[kind % 3]!)
    }
    // The box keeps each color in its own place, the new sheet before the old.
    b.box(BOX - 21, -27, 42, 12, 3, C.boxDark)
    const drop = clamp((v - FILING.release) / FILING.fall)
    for (const kind of [0, 1, 2]) {
      const x = slot(kind), rest = -20 + kind * 1.5
      b.at(x, rest, 0, () => sheet(kind), .8)
      if (kind === n % 3 && drop > 0 && drop < 1) b.at(x, FILING.over + HANG + (rest - FILING.over - HANG) * drop * drop, 0, () => sheet(kind), .8 + .2 * (1 - drop))
    }
    const land = pulse((v - FILING.release - FILING.fall) / .22) * 1.2
    b.at(BOX, 0, 0, () => {
      b.path('M-20-3-22-23H22L20-3Q20 0 17 0H-17Q-20 0-20-3Z', C.box)
      b.box(-24, -26, 48, 7, 3, C.boxLight)
      b.box(-8, -14, 16, 7, 2, C.paper)
      b.line('M-4-10.5H4', C.line, 1.8)
    }, 1 + land * .02, 1 - land * .03)
    // What is left to file, in the crook of his left hand. The next one moves
    // up as he takes the first.
    const stack = point(l.x + 14, l.y - 7)
    const taken = v > FILING.grab, up = ramp((v - FILING.carry) / .3)
    b.at(stack.x, stack.y, -.08, () => {
      for (let i = 3; i >= (taken ? 1 : 0); i--) {
        const back = Math.min(2, i - up)
        b.at(back * 2.2, -back * 2.2, back * .04, () => sheet(n + i))
      }
    })
    grasp(right)
    if (taken && v < FILING.release) {
      // Pulled off the pile by its edge, it swings down to hang from his fingers.
      const u = ramp((v - FILING.grab) / .12), hangs = lowered(p)
      const x = r.x - 24 * (1 - hangs) - 3 * hangs, y = r.y + 4 * (1 - hangs) + HANG * hangs
      b.at(stack.x + (x - stack.x) * u, stack.y + (y - stack.y) * u, -.08 * (1 - u), () => sheet(n), 1 + (nearness(r.z) - 1) * u)
    }
    grasp(right, 'front')
    grasp(left, 'fingers')
  },

  watch({ b, p, left, right, grasp }) {
    const end = right.joints[2], shown = p.show > .5
    grasp(left)
    // He reads it over his fingers; turned round, it lies in his palm.
    if (shown) grasp(right)
    b.at(end.x - 2 - p.show, end.y - 21 + 3 * p.show, 0, () => {
      const turn = { yaw: p.show * Math.PI, pitch: .3 * (1 - clamp(p.show)) }
      b.box(-2.5, -17, 5, 6, 2, C.brassDark)
      card(b, point(0, 0), turn, 2.5, C.brassDark, [0, 0],
        () => { b.oval(0, 0, 13, 13, C.brass); b.oval(0, 0, 9.5, 9.5, C.brassDark); b.oval(0, 0, 8.2, 8.2, C.brass); spark(b, 0, 0, 6, C.brassDark) },
        () => { b.oval(0, 0, 13, 13, C.brass); b.oval(0, 0, 10, 10, C.paper); b.line('M0-7V0L5 3', C.ink, 2.2); b.oval(0, 0, 1.6, 1.6, C.tie) })
    })
    grasp(right, shown ? 'front' : 'fingers')
  },

  tray({ b, t, left, right, grasp }) {
    const open = ramp((t - .6) / .35), at = right.joints[2]
    grasp(left)
    grasp(right)
    b.at(at.x + 1, at.y - 19, 0, () => {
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

  /** A cup of tea, for the harder moments, held out with both hands. */
  tea({ b, t, left, right, grasp }) {
    const l = left.joints[2], r = right.joints[2]
    grasp(left)
    grasp(right)
    b.at((l.x + r.x) / 2, (l.y + r.y) / 2 - 11, 0, () => {
      for (let i = 0; i < 2; i++) {
        const u = (t * .45 + i / 2) % 1, x = i * 9 - 5
        b.c.save()
        b.c.globalAlpha *= pulse(u) * .8
        b.line(`M${x} ${-23 - u * 9}q${4 * Math.sin(t * 2 + i)}-4 0-8t0-7`, C.furLight, 3)
        b.c.restore()
      }
      b.oval(0, 4.2, 24, 4, C.tieDark)
      b.oval(0, 2.8, 24, 3.6, C.tie)
      b.line('M13-15Q24-17 22-9 20-3 11-4', C.paperDark, 4)
      b.path('M-16-20H16Q16 0 6 2H-6Q-16 0-16-20Z', C.paper)
      b.path('M16-20Q16 0 6 2H0Q9-3 9-20Z', C.paperDark)
      b.oval(0, -20, 16, 4, C.muzzle)
      b.oval(0, -19.4, 13, 2.8, C.tea)
      b.path('M0-5C-9-11-5-16 0-12 5-16 9-11 0-5Z', C.tie)
    }, nearness((l.z + r.z) / 2) * .94)
    grasp(left, 'front')
    grasp(right, 'front')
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

/** 0 with his right hand at the pile, 1 with it over the box. */
const lowered = (p: Pose) => ramp((p.rx - 16) / 26)

/** Tools in his right hand alone. */
const RIGHT_ONLY: Tool[] = ['watch', 'tray']

/** Which way a hand must point to hold its tool, 0 being up; undefined leaves
 * it in line with the arm. */
export function aim(tool: Tool, side: 1 | -1, p: Pose): number | undefined {
  const inward = (turn: number) => -side * turn
  const s = clamp(p.show)
  switch (tool) {
    case 'pad': case 'exam': case 'calendar':
      return inward(side < 0 ? 1 - s * .35 : .5 + s * .15)
    case 'book': return inward(.95 - s * .3)
    case 'tea': return inward(1.4)
    case 'papers': return inward(side < 0 ? 1.1 : 1.5 + 1.2 * lowered(p))
    case 'tray': return side > 0 ? .1 : undefined
    case 'watch': return side > 0 ? .3 * s : undefined
    case 'lens': return side > 0 ? .05 : undefined
  }
}

/** Draws his hands, and between their fingers and thumbs whatever they hold. */
export function handsWith(b: Brush, tool: Tool, p: Pose, t: number, grip: number, left: Arm, right: Arm) {
  const draw = tool !== 'none' && HELD[tool]
  if (!draw || grip <= .5) {
    hand(b, left)
    hand(b, right)
    return
  }
  // Only the tool pops in; his hands stay on their sleeves, closing on it.
  const pivot = RIGHT_ONLY.includes(tool) ? right.joints[2] : point(0, left.joints[2].y)
  const size = .4 + .6 * ramp((grip - .5) * 2)
  const sized = (scale: number, what: () => void) => b.at(pivot.x, pivot.y, 0, () => b.at(-pivot.x, -pivot.y, 0, what), scale)
  const grasp = (arm: Arm, part?: Part) => sized(1 / size, () => hand(b, arm, part))
  sized(size, () => draw({ b, p, t, left, right, grasp }))
}
