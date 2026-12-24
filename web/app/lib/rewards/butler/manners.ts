// How Butler answers the learner's hand: a click makes him laugh or show off,
// a stroke pleases him, and he starts when he is caught asleep. The app and the
// website both use this.
import type { ButlerAct } from '~/lib/butlerActs'

const TRICKS: ButlerAct[] = ['giggle', 'cheer', 'serve', 'greet']
const LASTS: Partial<Record<ButlerAct, number>> = { giggle: 2.2, wake: 2.8 } // seconds
const STROKE = { travel: 1.6, turns: 2, pause: 450, lingers: 900 } // widths, changes of direction, ms

export class Manners {
  /** What he does instead of his usual act, if anything. */
  act: ButlerAct | null = null
  private count = 0
  private travel = 0
  private turns = 0
  private heading = 0
  private x = 0
  private at = -Infinity
  private stroked = -Infinity

  poke(asleep: boolean) {
    return this.act = asleep ? 'wake' : TRICKS[this.count++ % TRICKS.length]!
  }

  wake() { this.act = 'wake' }

  leave() { this.act = null }

  /** The pointer moved over him to `x`, on a picture `width` wide. */
  stroke(x: number, width: number, now: number) {
    const dx = x - this.x
    if (now - this.at > STROKE.pause) this.travel = this.turns = this.heading = 0
    else if (dx) {
      this.travel += Math.abs(dx) / width
      if (this.heading && Math.sign(dx) !== this.heading) this.turns++
      this.heading = Math.sign(dx)
    }
    this.x = x
    this.at = now
    // Back and forth, not just passing by.
    if (this.travel < STROKE.travel || this.turns < STROKE.turns) return
    this.stroked = now
    this.act = 'pat'
  }

  /** Lets go of a reaction once it is over. */
  settle(elapsed: number, now: number) {
    if (!this.act) return
    const over = this.act === 'pat' ? now - this.stroked > STROKE.lingers : elapsed > (LASTS[this.act] ?? 3)
    if (over) this.act = null
  }
}
