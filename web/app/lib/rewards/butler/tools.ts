// What he holds. Each tool is drawn between his arms and his hands, so the
// gloves close over it.
import { COLORS as C, type Brush } from './brush'
import { pulse, ramp, type Pose, type Tool } from './pose'

interface Held { b: Brush; p: Pose; t: number }

/** A sheet held up by the left hand, seen by the learner. */
function board({ b, p }: Held, back: string, draw: () => void) {
  b.at(p.lx + 23, p.ly - 12, -.05, () => {
    b.box(-24, -27, 48, 52, 6, back)
    b.box(-20, -22, 40, 43, 3, C.paper)
    draw()
  })
}

function pen({ b, p }: Held, color: string, tip: string) {
  b.at(p.rx, p.ry, .62, () => {
    b.box(-2.6, -24, 5.2, 27, 2.4, color)
    b.path('M-2.6 1h5.2L0 9z', tip)
  })
}

const tools: Record<Exclude<Tool, 'none'>, (h: Held) => void> = {
  lens() { /* drawn over the face, see lens() */ },

  book({ b, p, t }) {
    const x = (p.lx + Math.max(p.rx, 20)) / 2, y = p.ly - 2
    b.at(x, y, 0, () => {
      b.path('M0 17-33 12V-17L0-11 33-17V12Z', C.tie)
      b.path('M0 13Q-14 5-30 8V-20Q-14-22 0-14 14-22 30-20V8Q14 5 0 13Z', C.paper)
      b.path('M0 13Q5 8 9 7V-18Q4-17 0-14-4-17-9-18V7Q-5 8 0 13Z', C.paperDark)
      b.line('M-25-12-14-11M-25-5-14-4M-25 2-14 3M14-11 25-12M14-4 25-5M14 3 25 2', C.line, 2)
      const turn = (t % 3.9 - 3.4) / .5
      if (turn > 0) { // the page swings over
        const w = 30 * Math.cos(Math.PI * turn)
        b.path(`M0 13Q${w / 2} 0 ${w} ${4 - 8 * pulse(turn)}V${-22 - 8 * pulse(turn)}Q${w / 2}-26 0-14Z`, '#ffffff')
      }
    })
  },

  pad(h) {
    board(h, C.coatDark, () => {
      const row = Math.floor(h.t / 1.5) % 3
      for (let i = 0; i < 3; i++) {
        const length = i < row ? 1 : i === row ? Math.min(1, (h.t % 1.5) / 1.23) : 0
        if (length > .03) h.b.line(`M-13 ${i * 10 - 9}h${26 * length}`, i === row ? C.coat : C.line, 3)
      }
    })
    pen(h, C.vest, C.ink)
  },

  exam(h) {
    board(h, C.vestDark, () => {
      const beat = h.t / 1.2, row = Math.floor(beat) % 3
      for (let i = 0; i < 3; i++) {
        h.b.line(`M-14 ${i * 11 - 9}h12`, C.line, 3)
        const drawn = i < row ? 1 : i === row ? ramp((beat % 1 - .3) / .3) : 0
        if (drawn > .05) h.b.at(9, i * 11 - 10, 0, () => h.b.line('M-5 0-1 4 6-5', C.green, 3.4), drawn)
      }
    })
    pen(h, C.tie, C.tieDark)
  },

  calendar(h) {
    board(h, C.tie, () => {
      const { b } = h, day = Math.floor(h.t / 1.1) % 6
      b.box(-20, -22, 40, 11, 3, C.tie)
      for (let i = 0; i < 6; i++) {
        const x = (i % 3) * 12 - 12, y = Math.floor(i / 3) * 14 - 1
        const on = i < day ? 1 : i === day ? ramp((h.t % 1.1 - .55) / .2) : 0
        b.box(x - 4.5, y - 4.5, 9, 9, 2.5, C.paperDark)
        if (on) b.at(x, y, 0, () => b.box(-4.5, -4.5, 9, 9, 2.5, i === 5 ? C.vest : C.green), on)
      }
    })
    pen(h, C.coat, C.ink)
  },

  papers({ b, p, t }) {
    const u = (t % 1.4) / 1.4, n = Math.floor(t / 1.4)
    const tabs = [C.tie, C.vest, C.green]
    // The box he files into.
    b.path('M36-3 33-25H71L68-3Q68 0 65 0H39Q36 0 36-3Z', C.vestDark)
    b.box(31, -29, 42, 8, 3, C.vest)
    b.at(p.lx + 11, p.ly - 8, -.1, () => {
      for (let i = 2; i >= 0; i--) b.at(i * 2.5, -i * 2.5, i * .05, () => {
        b.box(-13, -17, 26, 33, 3, i ? C.paperDark : C.paper)
        b.box(-13, -17, 26, 7, 3, tabs[(n + i + 1) % 3]!)
      })
    })
    if (u < .62) b.at(p.rx + 2, p.ry - 7, u * .5, () => {
      b.box(-12, -16, 24, 31, 3, C.paper)
      b.box(-12, -16, 24, 7, 3, tabs[n % 3]!)
      b.line('M-6-2h12M-6 5h8', C.line, 2.4)
    }, 1 - .35 * ramp((u - .4) / .22))
  },

  tray({ b, p, t }) {
    const open = ramp((t - .6) / .35)
    b.at(p.rx, p.ry - 12, 0, () => {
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
      b.box(-26, -4, 52, 5.5, 2.7, C.steelDark)
      b.box(-26, -4, 52, 2.8, 1.4, C.steel)
    })
  },

  /** A cup of tea, for the harder moments. */
  tea({ b, p, t }) {
    b.at(p.rx - 1, p.ry - 13, 0, () => {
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

  watch({ b, p }) {
    b.line(`M17-41Q${p.rx + 3} ${p.ry + 22} ${p.rx} ${p.ry}`, C.brassDark, 2)
    b.at(p.rx - 2, p.ry - 11, 0, () => {
      b.oval(0, 0, 10.5, 10.5, C.brassDark)
      b.oval(0, -1, 10, 10, C.brass)
      b.oval(0, -1, 7.2, 7.2, C.paper)
      b.line('M0-5V-1L3 1', C.ink, 1.8)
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

export function drawTool(b: Brush, tool: Tool, p: Pose, t: number, grip: number) {
  if (tool === 'none' || grip < .02) return
  // Grow from between the hands rather than from the floor.
  const twoHanded = tool === 'book' || tool === 'papers'
  const oneHanded = tool === 'tray' || tool === 'watch' || tool === 'tea'
  const x = twoHanded ? 0 : oneHanded ? p.rx : p.lx
  const y = oneHanded ? p.ry : p.ly
  b.c.save()
  b.c.translate(x, y)
  b.c.scale(grip, grip)
  b.c.translate(-x, -y)
  tools[tool]({ b, p, t })
  b.c.restore()
}
