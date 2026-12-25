// A hand at the end of an arm: palm, three fingers and a thumb, all one shape.
import { COLORS as C, type Brush } from './brush'
import { along, type Arm } from './limbs'
import { clamp } from './pose'
import { nearness } from './space'

/** Which part to draw; a held thing goes between the fingers and the thumb. */
export type Part = 'all' | 'fingers' | 'thumb'

export function hand(b: Brush, { joints, side, wrist, palm, grip }: Arm, part: Part = 'all') {
  const end = joints[2], before = along(joints, .8)
  const dx = end.x - before.x, dy = end.y - before.y, dz = end.z - before.z
  const flat = Math.hypot(dx, dy) || 1
  // An arm pointing at the learner shows a shorter hand and a rounder cuff.
  const toward = clamp(Math.abs(dz) / (Math.hypot(flat, dz) || 1), 0, .9)
  const long = 1 - toward * .3
  const angle = Math.atan2(dy, dx) + Math.PI / 2
  // The dark edge is always away from the light, however the hand is held.
  const fall = angle + wrist, sx = Math.cos(fall) + 1.4 * Math.sin(fall), sy = 1.4 * Math.cos(fall) - Math.sin(fall)
  b.at(end.x, end.y, angle, () => {
    if (part !== 'thumb') cuff(b, toward)
    b.at(0, -2, wrist, () => {
      const thumb = side * (1 - 2 * palm) // passes through the middle as the hand turns over
      const reach = 11.5 * (1 - grip * .5) * long
      const shape = (color: string) => {
        if (part !== 'thumb') {
          b.oval(0, -6.5 * long, 8.4, 8.4 * long, color)
          for (const i of [-1, 0, 1]) finger(b, i * 5.4, -8 * long, i * (.1 + palm * .27), reach - Math.abs(i) * 1.8, 6.4, color)
        }
        if (part !== 'fingers') finger(b, thumb * 6.4, -3 * long, thumb * (.5 + palm * .5), 8 * (1 - grip * .2), 6, color)
      }
      b.at(sx, sy, 0, () => shape(C.shoe))
      shape(C.paw)
      if (part === 'thumb') return
      if (palm > .5) {
        b.oval(0, -6 * long, 4.8, 4 * long, C.pad)
        for (const i of [-1, 0, 1]) b.at(i * 5.2, -8 * long, i * .37, () => b.oval(0, 1.8 * Math.abs(i) - reach, 2, 2.4, C.pad))
      } else {
        for (const i of [-1, 1]) b.at(i * 2.7, -8 * long, i * .05, () => b.line(`M0 ${-reach - 1.5}V${-reach * .45}`, C.shoe, 1.3))
      }
    })
  }, nearness(end.z))
}

function finger(b: Brush, x: number, y: number, turn: number, length: number, width: number, color: string) {
  b.at(x, y, turn, () => b.line(`M0 0V${-length}`, color, width))
}

function cuff(b: Brush, toward: number) {
  const round = 1.5 + toward * 6
  b.oval(0, 3, 9.6, round, C.shirt)
  b.box(-9.6, -1.5, 19.2, 4.5, .5, C.shirt)
  b.oval(0, -2, 9.6, round * .8, C.shirt)
  b.line(`M-8.8 ${-1.4 + round * .5}Q0 ${-1.4 + round * 1.5} 8.8 ${-1.4 + round * .5}`, C.steel, 1.8)
}
