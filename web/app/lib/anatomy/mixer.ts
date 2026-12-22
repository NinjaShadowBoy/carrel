import { axisVector, boxCorners, corners, depthOf, fitProjection, haloOf, insetPlan, planOutline, sideSeam, slabOf, topTicks, type Plan } from './iso'

// A multichannel level mixer. A single scale across all steps keeps distances
// comparable. The guide track is 90 units long, with zero at the near end.
export function mixer(count: number, overhead: boolean) {
  const pitch = 46
  const width = count * pitch + 40
  const base = { x: 0, y: 0, w: width, d: 184, r: 8 }
  const p = fitProjection(boxCorners(base, -24, 15), 600, 390, {
    pad: 18, azimuth: overhead ? 90 : 58, elevation: overhead ? 90 : 37,
  })
  const slab = (plan: Plan, z: number, h: number, bevel = .5) => slabOf(plan, z, h, p, 4, bevel)
  const box = (x: number, y: number, w: number, d: number, r = 1) => ({ x, y, w, d, r })
  const row = <T>(n: number, fn: (i: number) => T) => Array.from({ length: n }, (_, i) => fn(i))
  const screws = (plan: Plan, inset: number, z: number) => corners(plan, inset)
    .map(([x, y]) => planOutline(box(x - 1.6, y - 1.6, 3.2, 3.2, 1.5), z, p, 4)
      + planOutline(box(x - 1, y - .25, 2, .5, .2), z, p, 2)).join('')
  const feet = corners(base, 14)
    .sort(([x, y], [a, b]) => depthOf([x, y, 0], p) - depthOf([a, b, 0], p))
    .flatMap(([x, y]) => [
      slab(box(x - 8, y - 8, 16, 16, 3), -24, 2),
      slab(box(x - 7, y - 7, 14, 14, 3), -22, 5),
    ])
  const rails = [5, width - 15].map(x => {
    const rail = box(x, 6, 10, 172, 3)
    return {
      body: slab(rail, 0, 6, 1.2),
      vents: row(18, i => planOutline(box(x + 2, 23 + i * 8, 6, 3), 6, p, 3)).join(''),
    }
  })
  const lanes = row(count, i => {
    const x = 20 + i * pitch
    const panel = box(x, 6, 43, 172, 4)
    const cap = box(x + 4, 127, 29, 16, 2)
    const track = box(x + 16, 36, 5, 104, 2)
    return {
      panel: slab(panel, 0, 2),
      screws: screws(panel, 5, 2),
      scale: topTicks(45, 135, 4.5, 5, x + 21, 2, [2.7 / p.scale, 5 / p.scale], p, 'y'),
      slot: planOutline(track, 2, p),
      lamps: row(10, j => planOutline(box(x + 34, 128 - j * 9, 4, 7), 2, p, 2)),
      bezel: slab(box(x + 8, 16, 27, 12, 2), 2, 1),
      switch: slab(box(x + 10, 18, 23, 8, 1.5), 3, 4),
      lamp: planOutline(box(x + 13, 20, 17, 4), 7, p),
      carriage: slab(box(x + 11, 129, 15, 12, 1.5), 2, 5),
      cap: slab(cap, 7, 7, 1.2),
      grip: [129, 131, 139, 141].map(y => planOutline(box(x + 8, y, 21, .5, .2), 14, p, 2)).join(''),
      indicator: planOutline(box(x + 5, 134, 27, 2, .5), 14, p),
      pad: slab(box(x + 7, 151, 29, 14, 2), 2, 2),
      badge: slab(box(x + 9, 153, 25, 10, 1.5), 4, 1),
    }
  })
  const [dx, dy] = axisVector(p, [0, -90, 0])
  return {
    feet, rails, lanes, shadow: haloOf(base, -24, 2, p),
    chassis: slab(base, -17, 17, 2), seam: sideSeam(base, -11, p, 4),
    groove: planOutline(insetPlan(base, 3), 0, p, 4),
    offset: (ratio: number) => `translate(${dx * ratio}px, ${dy * ratio}px)`,
  }
}
