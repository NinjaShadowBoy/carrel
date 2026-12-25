// A hand at the end of an arm: a palm, three fingers and a thumb. Every finger
// has its own shaded edge, which keeps them apart at any size.
import { COLORS as C, type Brush } from './brush'
import { along, type Arm } from './limbs'
import { clamp } from './pose'
import { nearness } from './space'

/** Which part to draw; a held thing goes between the fingers and the thumb. */
export type Part = 'all' | 'fingers' | 'thumb'

export function hand(b: Brush, { joints, side, angle, wrist, palm, grip }: Arm, part: Part = 'all') {
  const end = joints[2], before = along(joints, .8)
  const flat = Math.hypot(end.x - before.x, end.y - before.y) || 1, dz = end.z - before.z
  // An arm pointing at the learner shows a shorter hand and a rounder cuff.
  const toward = clamp(Math.abs(dz) / Math.hypot(flat, dz), 0, .9)
  const long = 1 - toward * .2
  // The dark edge is always away from the light, however the hand is held.
  const turn = angle + wrist
  const shade = (far: number) => [far * (Math.cos(turn) + 1.3 * Math.sin(turn)), far * (1.3 * Math.cos(turn) - Math.sin(turn))] as const
  const edged = (far: number, shape: (color: string) => void) => {
    b.at(...shade(far), 0, () => shape(C.pawDark))
    shape(C.paw)
  }
  b.at(end.x, end.y, angle, () => {
    if (part !== 'thumb') cuff(b, toward)
    b.at(0, -1, wrist, () => {
      if (part !== 'thumb') {
        const reach = (i: number) => (i ? 9.4 : 11.2) * (1 - grip * .5) * long
        const spread = .07 + palm * .27
        const base = (i: number, draw: () => void) => b.at(i * 4.9, -8.5 * long, i * spread, draw)
        const back = (color: string) => b.box(-8.3, -11.5 * long, 16.6, 12 * long, 6, color)
        b.at(...shade(1), 0, () => back(C.pawDark))
        // From the shaded side to the light, so that no edge is covered.
        const order = shade(1)[0] > 0 ? [1, 0, -1] : [-1, 0, 1]
        for (const i of order) base(i, () => edged(.9, color => b.line(`M0 0V${-reach(i)}`, color, 6.5)))
        back(C.paw)
        if (palm > .5) {
          b.oval(0, -7 * long, 5, 4.2 * long, C.pad)
          for (const i of order) base(i, () => b.oval(0, -reach(i), 2, 2.5, C.pad))
        }
      }
      if (part !== 'fingers') {
        const thumb = side * (1 - 2 * palm) // passes through the middle as the hand turns over
        b.at(thumb * 5, -4.5 * long, thumb * (.72 + palm * .25), () => {
          edged(.8, color => b.line(`M0 0V${-9.4 * (1 - grip * .15)}`, color, 6.4))
          b.oval(0, 0, 3.6, 3.6, C.paw) // grows out of the hand
        })
      }
    })
  }, nearness(end.z))
}

function cuff(b: Brush, toward: number) {
  const round = 1.5 + toward * 6
  b.oval(0, 3, 9.6, round, C.shirt)
  b.box(-9.6, -1.5, 19.2, 4.5, .5, C.shirt)
  b.oval(0, -2, 9.6, round * .8, C.shirt)
  b.line(`M-8.5 ${-1.4 + round * .5}Q0 ${-1.4 + round * 1.5} 8.5 ${-1.4 + round * .5}`, C.steel, 1.8)
}
