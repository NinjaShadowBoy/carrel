// The choreography: where every joint wants to be, t seconds into an act.
// Springs in rig.ts chase these targets, so a target may jump freely.
//
// Each act is a small scene: he notices, he feels something, then he acts.
// `take` counts how often he has done it, so good news is not always the same.
import type { ButlerAct } from '~/lib/butlerActs'
import { clamp, jump, pulse, steps, type Pose, type Tool } from './pose'

export interface Cue {
  pose: Partial<Pose>
  tool?: Tool
  /** Height above the floor; not sprung, a jump keeps its own arc. */
  lift?: number
  /** Fast strokes of the right hand, too quick for the springs. */
  pen?: [number, number]
  /** Notes in the air. */
  hum?: boolean
}

const { sin, floor, sign, abs } = Math

/** Small habits that break up standing still, one every eight seconds. */
export const HABIT = { every: 8, from: 4.6, lasts: 2.9 }

function habit(t: number): Cue {
  const n = floor(t / HABIT.every)
  const u = t - n * HABIT.every - HABIT.from
  if (u < 0 || u > HABIT.lasts) return { pose: {} }
  switch (n % 5) {
    case 0: // straightens his bow tie, and is pleased with it
      return { pose: steps(u,
        { lx: -14 + sin(u * 10) * 2.5, ly: -56, rx: 14 + sin(u * 10) * 2.5, ry: -56, headY: -4, headRoll: sin(u * 5) * .06, lookY: .7, pitch: -.4, browY: .5, smile: .5 },
        [1.5, { headY: -5, joy: 1, smile: 1, ears: .8, squash: -.03, lx: -40, rx: 40 }]) }
    case 1: // hums, rocking on his heels
      return { hum: true, pose: {
        lean: sin(u * 5) * .06, headRoll: sin(u * 5 - .6) * .1, headY: abs(sin(u * 5)) * -3, joy: 1, smile: .9, ears: .5,
        lx: -36, ly: -30, rx: 36, ry: -30,
      } }
    case 2: // checks the time
      return { tool: 'watch', pose: steps(u,
        { rx: 34, ry: -44, rz: 34, rgrip: .8, headRoll: .1, headY: 4, lookX: .7, lookY: .9, browY: -.2, lid: .15 },
        [1.25, { show: 1, rx: 44, ry: -56, rz: 34, rgrip: .8, browY: .9, smile: 1, ears: .8, headY: -2, headRoll: -.06, lookX: .1 }]) }
    case 3: // hears something, looks for it
      return { pose: steps(u,
        { lookX: -1, turn: -.9, headRoll: -.07, ears: 1, browY: .7, smile: .3 },
        [1.1, { lookX: 1, turn: .9, headRoll: .07, ears: 1, browY: .3, smile: .3 }],
        [2.1, { smile: .9, browY: .4 }]) }
    default: // looks at the learner, fondly
      return { pose: { headRoll: .13, headY: 1, pupil: .9, smile: 1, joy: u > 1 && u < 1.5 ? 1 : .15, browY: .5, ears: .5 } }
  }
}

function penStroke(t: number): [number, number] {
  // Writes a line, then lifts the pen back to the margin.
  const line = (t % 1.5) / 1.5
  const across = line < .82 ? line / .82 : 1 - (line - .82) / .18
  return [across * 18 - 9, (line < .82 ? sin(t * 26) * 1.7 : -3) + (floor(t / 1.5) % 3) * 6 - 6]
}

/** Glad and calm, after the excitement. */
const GLOW: Partial<Pose> = { smile: 1, joy: .3, pupil: .5, browY: .4, ears: .6, headRoll: .05 }
/** Hands on his heart. */
const HEART: Partial<Pose> = { lx: -13, ly: -40, rx: 11, ry: -51 }

const CHEERS: ((t: number) => Cue)[] = [
  (t) => { // jumps for joy, twice
    const { height, squash } = jump(t < 1.5 ? t % .75 : 9, t < .75 ? 10 : 8)
    const crouch = t < .13
    return { lift: height, pose: {
      ...GLOW, squash, joy: t < 2.5 ? 1 : .3, headY: crouch ? 7 : 1,
      ...(crouch ? { lx: -50, ly: -30, lz: -14, rx: 50, ry: -30, rz: -14, bend: .3 }
        : t < 2.1 ? { lx: -73, ly: -136 - sin(t * 14) * 5, rx: 73, ry: -136 + sin(t * 14) * 5, gape: 1, stance: 1.25, twist: sin(t * 7) * .3, pitch: -.35, headRoll: sin(t * 7) * .08 }
        : HEART),
    } }
  },
  (t) => { // winds up, then punches the air
    const { height, squash } = jump(t - .42, 11)
    if (t < .5) return { pose: { squash: .11 * clamp(t / .3), headY: 9, lean: -.05, bend: .25, twist: -.5, stance: 1.3, rx: 48, ry: -34, rz: -14, lx: -30, ly: -56, lz: 26, brow: -.8, lid: .15, smile: .5, ears: -.4 } }
    return { lift: height, pose: t < 1.9
      ? { squash, rx: 52, ry: -150 + pulse((t - 1.15) / .3) * 26, lx: -36, ly: -50, twist: .4, rfoot: t < 1 ? 6 : 0, stance: 1.2, lean: .05, headRoll: -.08, headY: 1, joy: 1, smile: 1, gape: 1, ears: 1 }
      : { ...GLOW, ...HEART, joy: t < 2.6 ? 1 : .3 } }
  },
  (t) => { // a little dance
    const beat = floor(t / .34), side = beat % 2 ? 1 : -1, hop = pulse((t % .34) / .34)
    if (t > 2.4) return { pose: { ...GLOW, twist: .12, bend: .1, ...HEART } }
    return { lift: hop * 5, pose: {
      twist: side * .45, turn: side * -.3, lfoot: side > 0 ? 7 * hop : 0, rfoot: side < 0 ? 7 * hop : 0, stance: 1.15, lean: side * .1, headRoll: side * -.14, headX: side * 5, squash: .05 - hop * .09, joy: 1, smile: 1, gape: .7, ears: 1,
      lx: side < 0 ? -66 : -30, ly: side < 0 ? -128 : -44, rx: side > 0 ? 66 : 30, ry: side > 0 ? -128 : -44,
    } }
  },
]

/** First he feels it with the learner. Only then does he help. */
const FEELS: Partial<Pose> = { headRoll: -.14, headY: 7, brow: 1, browY: .4, pupil: .7, smile: -.4, ears: -1, lookY: .1, squash: .03, twist: .12, bend: .1, ...HEART }

const COMFORTS: ((t: number) => Cue)[] = [
  (t) => { // brings a cup of tea
    if (t < 1.05) return { pose: FEELS }
    const nod = pulse((t - 2.1) / .4) + pulse((t - 2.6) / .4)
    return { tool: 'tea', pose: {
      rx: 58, ry: -48 + sin(t * 2) * .8, lx: 10, ly: -42, headRoll: .1, headY: 1 + nod * 5, lean: .03,
      brow: .35, browY: .5, pupil: .8, smile: .9, joy: t > 2 && t < 3 ? 1 : .12, ears: .1,
    } }
  },
  (t) => { // hand on heart, then: we go again
    if (t < 1) return { pose: FEELS }
    if (t < 1.35) return { pose: { squash: .07, headY: 6, brow: -.4, smile: .5, rx: 34, ry: -40, lx: -36, ly: -30 } }
    const pump = pulse((t - 1.75) / .4) + pulse((t - 2.25) / .4)
    return { pose: {
      headRoll: -.05, headY: pump * 5 - 2, brow: -.3, browY: .3, smile: 1, gape: t < 2.8 ? .55 : 0, joy: t > 2.7 ? .3 : 0, pupil: .5,
      rx: t < 3 ? 47 : 10, ry: t < 3 ? -84 + pump * 15 : -51, lx: t < 3 ? -36 : -9, ly: t < 3 ? -30 : -45, squash: pump * .035 - .02, ears: .7,
    } }
  },
]

const take = (scenes: ((t: number) => Cue)[]) => (t: number, n: number) => scenes[n % scenes.length]!(t)

/** Every so often he turns his work round: look! */
const SHOWS: Partial<Pose> = {
  show: 1, lx: -29, ly: -43, lz: 36, rx: 29, ry: -43, rz: 36, lgrip: .7, rgrip: .7, headY: -4, headRoll: .1, lookX: 0, lookY: 0, turn: 0,
  browY: .8, smile: 1, gape: .5, ears: .9, joy: .25, pupil: .5, squash: -.02,
}
/** Working on something in his left hand, `u` seconds in. */
const HOLDS: Partial<Pose> = { lx: -24, ly: -24, lz: 34, rz: 30, lgrip: .5, rgrip: .8 }

export const ACTS: Record<ButlerAct, (t: number, take: number) => Cue> = {
  idle: habit,

  greet(t) {
    if (t > 3) return habit(t - 3)
    return { pose: steps(t,
      { browY: 1, pupil: .6, ears: 1, headY: -5, squash: -.05, smile: .8, gape: .3 }, // it's you!
      [.32, { bend: .72, back: 1, twist: -.12, headY: 5, pitch: .1, turn: 0, squash: .03, lid: 1, rx: -7, ry: -25, rz: 34, lx: -66, ly: -46, lz: -14, smile: .9, ears: -.4 }], // a proper bow
      [1.05, { rx: 74 + sin(t * 12) * 10, ry: -138, headRoll: .11, lean: -.03, headY: -2, joy: 1, smile: 1, gape: .85, ears: 1 }],
      [2.6, { ...GLOW }]) }
  },

  think(t) {
    // Up to one side, up to the other, and a "hmm" in between.
    const u = t % 5, side = u < 2.2 ? 1 : -1
    const hmm = u > 1.9 && u < 2.5 || u > 4.5
    return { pose: {
      rx: 20, ry: -66 - pulse((t % .8) / .3) * 3.5, lx: 8, ly: -41, headRoll: .1 * side, headX: 3 * side, headY: hmm ? 3 : -2,
      lookX: hmm ? 0 : .8 * side, lookY: hmm ? .4 : -.9, lid: hmm ? 1 : 0, brow: hmm ? -.5 : .25, browY: hmm ? 0 : .7, smile: hmm ? 0 : .2, ears: hmm ? -.2 : .5,
    } }
  },

  search(t) {
    // Peers, stops, peers on: a steady sweep would look like a machine.
    const u = t % 4.4
    const found = u > 3.3
    const x = u < 1 ? -1 : u < 1.7 ? -.2 : u < 2.6 ? .9 : u < 3.3 ? .3 : 0
    return { tool: 'lens', pose: {
      headX: x * 9, headRoll: x * .08, lean: x * .05, lookX: x * .9, turn: x * .7, lookY: found ? 0 : .3, headY: found ? -4 : 2 + abs(x) * 2,
      rx: 44 + x * 10, ry: -80, lx: -38, ly: -34, brow: found ? 0 : -.5, browY: found ? 1 : 0, smile: found ? 1 : .3, gape: found ? .4 : 0, ears: found ? 1 : .3,
    } }
  },

  read(t) {
    const u = t % 9
    if (u > 6.4 && u < 8.7) return { tool: 'book', pose: { ...SHOWS, glasses: 1 } }
    const line = (u % 1.3) / 1.3
    const turning = pulse((t % 3.9 - 3.4) / .5)
    const good = u > 5.4 // something worth showing
    return { tool: 'book', pose: {
      lx: -29, ly: -28, lz: 34, rx: 29 - turning * 8, ry: -28 - turning * 12, rz: 34, lgrip: .5, rgrip: .5, glasses: 1, headY: good ? 0 : 4,
      headRoll: sin(t * .8) * .05, lookX: line * 1.4 - .7, turn: (line - .5) * .3, lookY: .8, pitch: .35, smile: good ? 1 : .5, browY: good ? 1 : 0, lid: .1, ears: good ? .9 : .1,
    } }
  },

  write(t) {
    const u = t % 8
    if (u > 5.7 && u < 7.7) return { tool: 'pad', pose: SHOWS }
    const muse = u > 2.8 && u < 3.9 // looks up for the right word
    return { tool: 'pad', pen: muse ? [2, -4] : penStroke(t), pose: {
      ...HOLDS, rx: 13, ry: -44, headRoll: muse ? .08 : -.07, headY: muse ? -1 : 4, lookX: muse ? .6 : penStroke(t)[0] / 14,
      lookY: muse ? -.9 : .85, turn: muse ? .4 : -.05, pitch: muse ? -.5 : .3, brow: muse ? .2 : -.5, browY: muse ? .7 : 0, smile: .5, lid: muse ? 0 : .12, ears: muse ? .7 : .1,
    } }
  },

  grade(t) {
    const u = t % 6
    if (u > 3.8 && u < 5.7) return { tool: 'exam', pose: { ...SHOWS, glasses: 1 } }
    const tick = pulse(((t % 1.2) / 1.2 - .3) / .35)
    return { tool: 'exam', pen: [tick * 7, -tick * 6], pose: {
      ...HOLDS, rx: 13, ry: -46 + (floor(t / 1.2) % 3) * 3, glasses: 1, headY: 3 + tick * 4, headRoll: .06 - tick * .04,
      lookX: .1, lookY: .8, pitch: .35, smile: .5 + tick * .5, browY: tick * .8, brow: -.3 + tick * .3, ears: tick,
    } }
  },

  plan(t) {
    const u = t % 6.6
    if (u > 4.5 && u < 6.3) return { tool: 'calendar', pose: SHOWS }
    const day = floor(t / 1.1)
    const done = pulse((t % 1.1 - .5) / .35)
    return { tool: 'calendar', pen: [0, done * 4], pose: {
      ...HOLDS, rx: 4 + (day % 3) * 7, ry: -46 + (floor(day / 3) % 2) * 4, headY: 3 + done * 2.5, headRoll: -.05,
      lookX: (day % 3) * .4 - .4, lookY: .8, pitch: .35, smile: .6 + done * .4, browY: done * .6, ears: .2 + done * .5,
    } }
  },

  sort(t) {
    const u = (t % 1.4) / 1.4
    const away = pulse(u)
    return { tool: 'papers', pose: {
      lx: -30, ly: -39, rx: -8 + away * 55, ry: -45 - sin(Math.PI * u) * 14, headX: away * 6 - 3, headRoll: away * .12 - .05,
      lookX: away * 1.7 - .8, lookY: .7, lean: away * .05 - .01, squash: pulse((u - .5) / .3) * .03, smile: .7, browY: away * .5, ears: away * .8,
    } }
  },

  serve(t) {
    // Keeps the secret for a moment, then lifts the cloche.
    const open = t > .75
    return { tool: 'tray', pose: {
      rx: 59, ry: -58 + sin(t * 2.2), lx: open ? -52 : -30, ly: open ? -52 : -39, lean: open ? -.05 : .02, headRoll: open ? .1 : -.05, headX: 2, headY: open ? -3 : 3,
      lookX: open ? .1 : .8, lookY: open ? 0 : .2, lid: open ? 0 : .2, browY: open ? .9 : .2, smile: 1, gape: open && t < 2.6 ? .6 : 0, joy: t > 1.5 && t < 2.6 ? 1 : 0,
      squash: open ? -.02 : .03, ears: open ? 1 : .2,
    } }
  },

  cheer: take(CHEERS),
  comfort: take(COMFORTS),

  sleep(t) {
    const slow = sin(t * 1.4)
    return { pose: {
      headY: 11 - slow * 3.5, headRoll: .17 + slow * .02, lean: .02, lid: 1, smile: .3, gape: slow < -.2 ? .18 : 0, round: 1, browY: -.3,
      lx: -15, ly: -28 - slow * 1.5, rx: 13, ry: -37 - slow * 1.5, squash: -slow * .018, ears: -1,
    } }
  },

  giggle(t) {
    if (t > 1.7) return { pose: GLOW }
    const shake = sin(t * 27) * (1 - clamp((t - .9) / .8))
    return { pose: steps(t,
      { squash: .15, pupil: -1, browY: 1.2, gape: .5, round: 1, ears: 1, lx: -50, ly: -50, rx: 50, ry: -50 }, // oh!
      [.17, { squash: shake * .03 + .02, headY: 3 + shake * 3, headRoll: -.1 + sin(t * 5) * .06, lean: sin(t * 5) * .04, joy: 1, smile: 1, gape: .9, lx: -17, ly: -27, rx: 15, ry: -36, ears: .2 }]) }
  },

  pat(t) {
    return { pose: {
      headRoll: sin(t * 3.2) * .09, headX: sin(t * 3.2) * 4, headY: 5, pitch: -.3, squash: .035, joy: t > .12 ? 1 : 0, smile: 1, ears: -.8,
      lx: -15, ly: -30, rx: 13, ry: -39, browY: .5,
    } }
  },

  wake(t) {
    const { height } = jump(t + .14, 5)
    return { lift: height, pose: steps(t,
      { pupil: -1, browY: 1.3, ears: 1, headY: -2, squash: -.04, gape: .6, round: 1, lx: -54, ly: -58, rx: 54, ry: -58 }, // I was not asleep
      [.5, { lookX: -1, turn: -.9, ears: 1, browY: .6, smile: 0 }],
      [.85, { lookX: 1, turn: .9, ears: 1, browY: .6, smile: 0 }],
      [1.2, { lx: -14 + sin(t * 14) * 2, ly: -56, rx: 14 + sin(t * 14) * 2, ry: -56, headY: -4, lookY: .4, brow: .4, smile: .3 }],
      [1.95, { ...GLOW, brow: .3, joy: 1, headRoll: .1 }]) }
  },
}
