// Turns acts into motion. Every joint is a spring, so he starts softly, passes
// his mark a little and settles, and can change act at any moment.
import type { ButlerAct } from '~/lib/butlerActs'
import { ACTS, HABIT } from './acts'
import { JOINTS, pulse, REST, type Joint, type Pose, type Tool } from './pose'

const STEP = 1 / 120
// [stiffness, damping]; less damping than critical gives the overshoot.
const BODY = [150, 16], HEAD = [115, 14], HAND = [210, 21], FACE = [420, 34]
const SPRINGS: Partial<Record<Joint, number[]>> = {
  squash: BODY, lean: BODY, headX: HEAD, headY: HEAD, headRoll: HEAD,
  lx: HAND, ly: HAND, rx: HAND, ry: HAND, ears: [260, 13],
}
const BLINK = { every: 4.3, at: 3.1, lasts: .17 }

/** What the painter needs for one frame. */
export interface Frame {
  act: ButlerAct
  t: number
  pose: Pose
  /** How fast the head moves; ears and tuft trail behind it. */
  drag: { x: number; y: number }
  tool: Tool
  grip: number // 0 .. 1, the tool popping in and out of his hands
  lift: number
  breath: number
  still: boolean
}

export class Rig {
  private act: ButlerAct = 'idle'
  private t = 0
  private age = 0
  private spare = 0
  private lift = 0
  private pen: [number, number] = [0, 0]
  private tool: Tool = 'none'
  private grip = 0
  private pose = { ...REST }
  private speed = Object.fromEntries(JOINTS.map(j => [j, 0])) as unknown as Pose

  play(act: ButlerAct) {
    this.act = act
    this.t = 0
  }

  get elapsed() { return this.t }

  /** `gaze` is where the pointer is, -1 .. 1, when he is free to look at it. */
  advance(seconds: number, gaze?: { x: number; y: number }) {
    // After a pause (hidden tab, long task) pick up where he was.
    this.spare += Math.min(seconds, .1)
    while (this.spare >= STEP) {
      this.spare -= STEP
      this.step(gaze)
    }
  }

  private step(gaze?: { x: number; y: number }) {
    this.t += STEP
    this.age += STEP
    const cue = ACTS[this.act](this.t)
    const target = { ...REST, ...cue.pose }
    if (gaze && cue.pose.lookX === undefined && cue.pose.lookY === undefined) {
      target.lookX = gaze.x
      target.lookY = gaze.y
      target.headX += gaze.x * 3
      target.headRoll += gaze.x * .04
    }
    for (const joint of JOINTS) {
      const [stiffness, damping] = SPRINGS[joint] ?? FACE
      this.speed[joint] += ((target[joint] - this.pose[joint]) * stiffness! - this.speed[joint] * damping!) * STEP
      this.pose[joint] += this.speed[joint] * STEP
    }
    this.lift = cue.lift ?? 0
    this.pen = cue.pen ?? [0, 0]
    // Put the old tool away before taking the next one.
    const wanted = cue.tool ?? 'none'
    if (this.tool !== wanted && this.grip < .04) this.tool = wanted
    const hold = this.tool === wanted && wanted !== 'none' ? 1 : 0
    this.grip += (hold - this.grip) * (1 - Math.exp(-STEP * 14))
  }

  frame(): Frame {
    const pose = { ...this.pose }
    pose.lid = Math.max(pose.lid, pulse((this.age % BLINK.every - BLINK.at) / BLINK.lasts))
    pose.rx += this.pen[0] * this.grip
    pose.ry += this.pen[1] * this.grip
    return {
      act: this.act, t: this.t, pose, tool: this.tool, grip: this.grip, lift: this.lift, still: false,
      drag: { x: this.speed.headX + this.speed.headRoll * 40, y: this.speed.headY - this.speed.squash * 60 },
      breath: Math.sin(this.age * (this.act === 'sleep' ? 1.4 : 2.2)),
    }
  }

  /** Seconds until something moves again, or 0 while he is moving. */
  rest(): number {
    if (this.act !== 'idle' || this.grip > .01) return 0
    if (JOINTS.some(j => Math.abs(this.speed[j]) > .02)) return 0
    const blink = BLINK.at - this.age % BLINK.every
    const habit = HABIT.from - this.t % HABIT.every
    if (blink < 0 && blink > -BLINK.lasts || habit < 0) return 0
    return Math.max(0, Math.min(blink < 0 ? blink + BLINK.every : blink, habit) - .02)
  }

  /** Skip time while nothing moves. */
  skip(seconds: number) {
    this.t += seconds
    this.age += seconds
  }
}

// The moment that best tells each act, for people who prefer no motion.
const KEY_MOMENT: Partial<Record<ButlerAct, number>> = { greet: 1.7, comfort: 1.2, cheer: 2, serve: 2, sort: .7 }

export function stillFrame(act: ButlerAct): Frame {
  const t = KEY_MOMENT[act] ?? 1
  const { pose, tool = 'none' } = ACTS[act](t)
  return {
    act, t, pose: { ...REST, ...pose, squash: 0 }, drag: { x: 0, y: 0 }, tool, grip: tool === 'none' ? 0 : 1,
    lift: 0, breath: 0, still: true,
  }
}
