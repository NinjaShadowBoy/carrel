// The choreography: where every joint wants to be, t seconds into an act.
// Springs in rig.ts chase these targets, so a target may jump freely.
import type { ButlerAct } from '~/lib/butlerActs'
import { clamp, jump, pulse, type Pose, type Tool } from './pose'

export interface Cue {
  pose: Partial<Pose>
  tool?: Tool
  /** Height above the floor; not sprung, a jump keeps its own arc. */
  lift?: number
  /** Fast strokes of the right hand, too quick for the springs. */
  pen?: [number, number]
}

const { sin, floor, sign } = Math

/** Small habits that break up standing still, one every ten seconds. */
export const HABIT = { every: 10, from: 6, lasts: 2.4 }

function habit(t: number): Cue {
  const n = floor(t / HABIT.every)
  const u = t - n * HABIT.every - HABIT.from
  if (u < 0 || u > HABIT.lasts) return { pose: {} }
  switch (n % 3) {
    case 0: // straightens his bow tie
      return { pose: {
        lx: -13 + sin(u * 9) * 2, ly: -66, rx: 13 + sin(u * 9) * 2, ry: -66,
        headY: -3, headRoll: sin(u * 4.5) * .05, lookY: -.3, lid: .25, smile: .8,
      } }
    case 1: // checks the time
      return { tool: 'watch', pose: { rx: 21, ry: -55, headRoll: .09, headY: 3, lookX: .55, lookY: .95, ears: .3 } }
    default: // looks around the room
      return { pose: { lookX: u < 1.1 ? -1 : 1, headX: u < 1.1 ? -4 : 4, headRoll: u < 1.1 ? -.06 : .06, ears: 1 } }
  }
}

function penStroke(t: number): [number, number] {
  // Writes a line, then lifts the pen back to the margin.
  const line = (t % 1.5) / 1.5
  const across = line < .82 ? line / .82 : 1 - (line - .82) / .18
  return [across * 18 - 9, (line < .82 ? sin(t * 26) * 1.7 : -3) + (floor(t / 1.5) % 3) * 6 - 6]
}

export const ACTS: Record<ButlerAct, (t: number) => Cue> = {
  idle: habit,

  greet(t) {
    if (t < .85) { // a proper bow first
      return { pose: { headY: 17, headRoll: .1, lean: .07, squash: .05, lid: 1, rx: 7, ry: -43, lx: -36, ly: -34, smile: .8 } }
    }
    if (t < 2.9) {
      return { pose: { rx: 77 + sin(t * 11) * 8, ry: -138, headRoll: .09, lean: -.03, joy: 1, smile: 1, gape: .8, ears: 1 } }
    }
    return habit(t - 2.9)
  },

  think(t) {
    const side = sign(sin(t * .8 + .6))
    return { pose: {
      rx: 19, ry: -72 + sin(t * 5) * 1.2, lx: 9, ly: -44, headRoll: .1 * side, headX: 3 * side, headY: -2,
      lookX: .75 * side, lookY: -.85, brow: .35, smile: .15, ears: .4,
    } }
  },

  search(t) {
    const sweep = sin(t * 1.7)
    return { tool: 'lens', pose: {
      headX: sweep * 9, headRoll: sweep * .07, lean: sweep * .045, lookX: sweep * .9, lookY: .15,
      rx: 41 + sweep * 9, ry: -84, lx: -37, ly: -36, brow: -.4, smile: .35, ears: 1,
    } }
  },

  read(t) {
    const line = (t % 1.3) / 1.3
    const turning = pulse((t % 3.9 - 3.4) / .5)
    return { tool: 'book', pose: {
      lx: -27, ly: -38, rx: 27 - turning * 22, ry: -38 - turning * 9, glasses: 1, headY: 5,
      headRoll: sin(t * .8) * .04, lookX: line * 1.4 - .7, lookY: .85, smile: .5, lid: .12, ears: .2,
    } }
  },

  write(t) {
    return { tool: 'pad', pen: penStroke(t), pose: {
      lx: -25, ly: -34, rx: 8, ry: -42, headRoll: -.09, headY: 4, lookX: penStroke(t)[0] / 14, lookY: .9,
      brow: -.35, smile: .4, lid: .1, ears: .2,
    } }
  },

  grade(t) {
    const beat = (t % 1.2) / 1.2
    const tick = pulse((beat - .3) / .35)
    return { tool: 'exam', pen: [tick * 7, -tick * 6], pose: {
      lx: -25, ly: -34, rx: 13, ry: -52 + (floor(t / 1.2) % 3) * 9, glasses: 1, headY: 3 + tick * 3, headRoll: .06,
      lookX: .1, lookY: .85, smile: .45 + tick * .5, brow: -.15, ears: tick,
    } }
  },

  plan(t) {
    const day = floor(t / 1.1)
    return { tool: 'calendar', pen: [0, pulse((t % 1.1 - .45) / .3) * 3], pose: {
      lx: -26, ly: -34, rx: -5 + (day % 3) * 9, ry: -44 + (floor(day / 3) % 2) * 8, headY: 3, headRoll: -.05,
      lookX: (day % 3) * .4 - .4, lookY: .85, smile: .6, ears: .3,
    } }
  },

  sort(t) {
    const u = (t % 1.4) / 1.4
    const away = pulse(u)
    return { tool: 'papers', pose: {
      lx: -30, ly: -40, rx: -8 + away * 55, ry: -46 - sin(Math.PI * u) * 12, headX: away * 5 - 2, headRoll: away * .09 - .04,
      lookX: away * 1.7 - .8, lookY: .7, lean: away * .03, smile: .6, ears: away * .6,
    } }
  },

  serve(t) {
    const reveal = clamp((t - .6) * 3)
    return { tool: 'tray', pose: {
      rx: 60, ry: -60 + sin(t * 2.2), lx: -30, ly: -40, lean: -.03, headRoll: .08, headX: 2, lookX: .75 - reveal * .5,
      lookY: .15 - reveal * .2, smile: .7 + reveal * .3, gape: reveal * .35, ears: reveal,
    } }
  },

  cheer(t) {
    const { height, bend } = jump(t < 1.8 ? t % .9 : 9)
    const up = t < 2.4
    return { lift: height, pose: {
      squash: bend * .018 - height * .004, joy: 1, smile: 1, gape: up ? 1 : .5, ears: 1,
      lx: up ? -75 : -43, ly: up ? -138 - sin(t * 13) * 5 : -31, rx: up ? 75 : 43, ry: up ? -138 + sin(t * 13) * 5 : -31,
      headRoll: sin(t * 7) * (up ? .07 : .025), headY: -3,
    } }
  },

  comfort(t) {
    if (t < .9) {
      return { pose: { headRoll: -.15, headY: 5, brow: 1, smile: -.35, lx: -34, ly: -34, rx: 12, ry: -50, ears: -1, lookY: .2 } }
    }
    const pump = pulse((t - .95) / .45) + pulse((t - 1.5) / .45)
    return { pose: {
      headRoll: -.05, headY: pump * 3, brow: .2, smile: .85, gape: pump * .4, lx: -36, ly: -34,
      rx: 41, ry: t < 2.6 ? -70 - pump * 15 : -31, squash: pump * .02, ears: .4,
    } }
  },

  sleep() {
    return { pose: { headY: 11, headRoll: .15, lean: .02, lid: 1, smile: .25, lx: -9, ly: -36, rx: 9, ry: -34, ears: -1 } }
  },
}
