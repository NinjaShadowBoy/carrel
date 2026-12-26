// What happens in the air around him.
import { COLORS as C, type Brush } from './brush'
import { clamp, pulse, ramp } from './pose'
import type { Frame } from './rig'
import { heart, note, spark } from './tools'

const CONFETTI = [C.vest, C.tie, C.green, C.coat, C.pad]

/** Bursts from behind him, slows in the air, then flutters down. */
function confetti(b: Brush, t: number) {
  for (let i = 0; i < 22; i++) {
    const side = i % 2 ? 1 : -1
    const u = (t - .32 - (i % 4) * .03) / (1.5 + (i * 7 % 5) * .13)
    if (u <= 0 || u >= 1) continue
    const thrown = 1 - (1 - u) ** 4
    const x = side * (30 + (24 + i * 37 % 44) * thrown) + Math.sin(u * 9 + i) * 4 * u
    const y = -104 - (30 + i * 23 % 56) * thrown + 125 * u * u
    const small = ramp(u / .08) * (1 - ramp((u - .75) / .25))
    if (i % 5 === 0) spark(b, x, y, 8 * small)
    else b.at(x, y, u * (4 + i % 5) * side, () => {
      if (i % 3) b.box(-4.6, -3, 9.2, 6, 1.8, CONFETTI[i % 5]!)
      else b.oval(0, 0, 3.8, 3.8, CONFETTI[i % 5]!)
    }, small, small * Math.cos(u * 11 + i)) // turning over as it falls
  }
}

/** `count` things rising in turn; `draw` gets each one's place and size. */
function rising(f: Frame, count: number, pace: number, draw: (x: number, y: number, size: number, i: number) => void) {
  for (let i = 0; i < count; i++) {
    const u = f.still ? .25 + i * .22 : f.t * pace - i / count
    if (u < 0) continue // none before its turn
    const v = u % 1
    draw(Math.sin(v * 6 + i * 2) * 4, -v * 34, ramp(v / .2) * (1 - ramp((v - .7) / .3)), i)
  }
}

export function effects(b: Brush, f: Frame) {
  const { t } = f
  switch (f.act) {
    case 'cheer':
      confetti(b, f.still ? .9 : t)
      break
    case 'pat':
      rising(f, 3, .55, (x, y, s, i) => heart(b, [-68, 66, 74][i]! + x, -132 + y - i * 5, s * (8 + i % 2 * 3), x * .05))
      break
    case 'think':
      for (let i = 0; i < 3; i++) {
        const up = f.still ? .4 : pulse((t % 1.6 - i * .18) / .6)
        b.oval(62 + i * 11, -158 - i * 7 - up * 4, 3 + i * 1.2 + up, 3 + i * 1.2 + up, i === 2 ? C.fur : C.furDark)
      }
      break
    case 'sleep':
      rising(f, 3, .3, (x, y, s) => b.at(58 - y * .5 + x, -148 + y, .15, () => b.line('M-5-5H5L-5 5H5', C.furDark, 3.2), s * (.6 - y * .016)))
      break
    case 'wake': { // three little lines of surprise
      const u = clamp(t / .45)
      // Beside the ear: above his head they would hide behind the tuft.
      if (u < 1) for (const a of [.6, .84, 1.08]) b.at(Math.sin(a) * 74, -117 - Math.cos(a) * 74, a, () => {
        b.line(`M0 ${-3 - u * 9}V${-9 - u * 10}`, C.vest, 4)
      }, 1 - ramp((u - .6) / .4))
      break
    }
    case 'greet':
      if (t > 1.1 && t < 2.9) {
        const s = 7 * pulse((t % .7) / .7)
        spark(b, 92, -170, s)
        spark(b, 60, -176, 6 - s * .8, C.tie)
      }
      break
    case 'comfort':
      if (f.take % 2) rising(f, 2, .4, (x, y, s, i) => heart(b, 60 + x + i * 12, -138 + y, s * 7))
  }
  if (f.hum) rising(f, 2, .7, (x, y, s, i) => note(b, 64 + i * 13 + x, -140 + y, s, x * .05))
}
