// Turns acts into motion. Every joint is a spring, so he starts softly, passes
// his mark a little and settles, and can change act at any moment.
import type { ButlerAct } from '~/lib/butlerActs'
import { ACTS, HABIT } from './acts'
import { clamp, JOINTS, pulse, REST, type Joint, type Pose, type Tool } from './pose'

const STEP = 1 / 120
// [stiffness, damping]; less damping than critical gives the overshoot.
const BODY = [190, 15], HEAD = [135, 14], HAND = [230, 20], FACE = [480, 36]
const SPRINGS: Partial<Record<Joint, number[]>> = {
  squash: BODY, lean: BODY, bend: BODY, twist: [90, 12], stance: BODY, back: BODY, lfoot: HAND, rfoot: HAND, headX: HEAD, headY: HEAD, headRoll: HEAD,
  turn: HEAD, pitch: HEAD,
  lx: HAND, ly: HAND, rx: HAND, ry: HAND, lz: HAND, rz: HAND, show: [120, 15], ears: [280, 13], browY: [420, 24], brow: [420, 26],
}
const BLINK = { every: 3.7, at: 2.4, lasts: .18 }
const WIDE_EYED: ButlerAct[] = ['greet', 'giggle', 'wake'] // these open on surprise
const FALL = 170 // how fast he comes down when a jump is cut short

/** Something loose that follows a movement late and swings past it. */
class Loose {
  x = 0
  y = 0
  private vx = 0
  private vy = 0
  constructor(private stiffness: number, private damping: number) {}

  step(x: number, y: number) {
    this.vx += ((x - this.x) * this.stiffness - this.vx * this.damping) * STEP
    this.vy += ((y - this.y) * this.stiffness - this.vy * this.damping) * STEP
    this.x += this.vx * STEP
    this.y += this.vy * STEP
  }

  get swinging() { return Math.hypot(this.x, this.y) + Math.hypot(this.vx, this.vy) * .1 > .4 }
}

/** What the painter needs for one frame. */
export interface Frame {
  act: ButlerAct
  t: number
  pose: Pose
  take: number
  /** Ears, tuft and bow tie, trailing behind the head. */
  trail: { x: number; y: number }
  /** Hands flopping at the wrist, radians. */
  wrists: { left: number; right: number }
  /** Tail and coat tails, heavier and later. */
  weight: { x: number; y: number }
  tool: Tool
  grip: number // 0 .. 1, the tool popping in and out of his hands
  lift: number
  breath: number
  hum: boolean
  still: boolean
}

export class Rig {
  private act: ButlerAct = 'idle'
  private t = 0
  private age = 0
  private spare = 0
  private lift = 0
  private hum = false
  private takes: Partial<Record<ButlerAct, number>> = {}
  private trail = new Loose(260, 11)
  private weight = new Loose(120, 8)
  private wrists = new Loose(330, 15) // x is the left one, y the right one
  private startled = -1 // when he last had a reason to blink
  private pen: [number, number] = [0, 0]
  private tool: Tool = 'none'
  private grip = 0
  private pose = { ...REST }
  private speed = Object.fromEntries(JOINTS.map(j => [j, 0])) as unknown as Pose

  play(act: ButlerAct) {
    this.takes[act] = (this.takes[act] ?? -1) + 1
    // A blink hides the change of expression, as it does for people.
    if (act !== this.act && !WIDE_EYED.includes(act)) this.startled = this.age
    this.act = act
    this.t = 0
  }

  /** Come up from a crouch, for the first time he is seen. */
  enter() {
    this.pose.squash = .34
    this.pose.headY = 12
    this.speed.squash = -2
  }

  private get take() { return this.takes[this.act] ?? 0 }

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
    const cue = ACTS[this.act](this.t, this.take)
    const target = { ...REST, ...cue.pose }
    if (gaze && cue.pose.lookX === undefined && cue.pose.lookY === undefined) {
      target.lookX = gaze.x
      target.lookY = gaze.y
      target.headX += gaze.x * 3
      target.headRoll += gaze.x * .05
      // Someone close by is a pleasure.
      const near = clamp((.42 - Math.hypot(gaze.x, gaze.y)) / .2)
      target.ears += near * .6
      target.browY += near * .5
      target.pupil += near * .5
      target.smile = Math.min(1, target.smile + near * .3)
    }
    // Raised hands show their palms.
    if (cue.pose.lpalm === undefined) target.lpalm = target.ly < -98 ? 1 : 0
    if (cue.pose.rpalm === undefined) target.rpalm = target.ry < -98 ? 1 : 0
    if (cue.pose.lgrip === undefined && target.lpalm) target.lgrip = 0
    if (cue.pose.rgrip === undefined && target.rpalm) target.rgrip = 0
    // The eyes go first, the head comes after them.
    if (cue.pose.turn === undefined) target.turn = target.lookX * .55
    if (cue.pose.pitch === undefined) target.pitch = target.lookY * .45
    if (cue.pose.twist === undefined) target.twist = target.turn * .3
    for (const joint of JOINTS) {
      const [stiffness, damping] = SPRINGS[joint] ?? FACE
      this.speed[joint] += ((target[joint] - this.pose[joint]) * stiffness! - this.speed[joint] * damping!) * STEP
      this.pose[joint] += this.speed[joint] * STEP
    }
    const height = Math.max(cue.lift ?? 0, this.lift - FALL * STEP)
    const rising = (height - this.lift) / STEP
    this.lift = height
    this.hum = !!cue.hum
    const { headX, headY, headRoll, squash, lean } = this.speed
    this.trail.step(headX + headRoll * 45 + lean * 100, headY + squash * 90 - rising * .9)
    // A hand drags behind its arm: sideways when raised, less when it hangs.
    const flop = (vx: number, vy: number, y: number) => clamp(-(vx * (y < -80 ? 1 : -.5) + vy * .25) * .0022, -.7, .7)
    this.wrists.step(flop(this.speed.lx, -this.speed.ly, this.pose.ly), flop(this.speed.rx, this.speed.ry, this.pose.ry))
    this.weight.step(lean * 160 + headX * .6, squash * 60 - rising * .9)
    this.pen = cue.pen ?? [0, 0]
    // Put the old tool away before taking the next one.
    const wanted = cue.tool ?? 'none'
    if (this.tool !== wanted && this.grip < .04) this.tool = wanted
    const hold = this.tool === wanted && wanted !== 'none' ? 1 : 0
    this.grip += (hold - this.grip) * (1 - Math.exp(-STEP * 14))
  }

  frame(): Frame {
    const pose = { ...this.pose }
    const blink = Math.max(pulse((this.age % BLINK.every - BLINK.at) / BLINK.lasts), this.startled < 0 ? 0 : pulse((this.age - this.startled) / BLINK.lasts)) * (pose.pupil < -.3 ? 0 : 1)
    pose.lid = Math.max(pose.lid, blink)
    pose.rx += this.pen[0] * this.grip
    pose.ry += this.pen[1] * this.grip
    return {
      act: this.act, t: this.t, pose, tool: this.tool, grip: this.grip, lift: this.lift, take: this.take, hum: this.hum, still: false,
      trail: { x: this.trail.x, y: this.trail.y }, weight: { x: this.weight.x, y: this.weight.y },
      wrists: { left: this.wrists.x, right: this.wrists.y },
      breath: Math.sin(this.age * (this.act === 'sleep' ? 1.4 : 2.2)),
    }
  }

  /** Seconds until something moves again, or 0 while he is moving. */
  rest(): number {
    if (this.act !== 'idle' || this.grip > .01 || this.trail.swinging || this.weight.swinging) return 0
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
const KEY_MOMENT: Partial<Record<ButlerAct, number>> = { read: 7.4, write: 6.8, grade: 5, plan: 5.9, greet: 1.7, comfort: 1.6, cheer: 1.9, serve: 1.3, sort: .7, wake: 2.2 }

export function stillFrame(act: ButlerAct): Frame {
  const t = KEY_MOMENT[act] ?? 1
  const { pose, tool = 'none' } = ACTS[act](t, 0)
  return {
    act, t, pose: { ...REST, ...pose, squash: 0 }, trail: { x: 0, y: 0 }, weight: { x: 0, y: 0 }, wrists: { left: 0, right: 0 }, take: 0, hum: false, tool, grip: tool === 'none' ? 0 : 1,
    lift: 0, breath: 0, still: true,
  }
}
