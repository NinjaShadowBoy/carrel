import { boxCorners, fitProjection, haloOf, planOutline, slabOf, type Plan } from './iso'

// In plan view the same twelve tokens unfold into two columns. Otherwise
// the top token would hide the entire stack when seen from above.
export function stacks(count: number, overhead: boolean) {
  const pitch = 52
  const base = { x: 0, y: 0, w: count * pitch + 12, d: overhead ? 144 : 64, r: 5 }
  const p = fitProjection(boxCorners(base, -9, overhead ? 5 : 112), 600, 390, {
    pad: 22, azimuth: overhead ? 90 : 68, elevation: overhead ? 90 : 27,
  })
  const slab = (plan: Plan, z: number, h: number) => slabOf(plan, z, h, p, 3, .7)
  const lanes = Array.from({ length: count }, (_, i) => {
    const x = 9 + i * pitch
    const panel = { x, y: 6, w: 46, d: base.d - 12, r: 4 }
    const tokens = Array.from({ length: 12 }, (_, j) => {
      const tile = overhead
        ? { x: x + 3 + j % 2 * 21, y: 115 - Math.floor(j / 2) * 21, w: 19, d: 19, r: 3 }
        : { x: x + 4, y: 13, w: 38, d: 38, r: 4 }
      const z = overhead ? 2 : 2 + j * 9
      return { body: slab(tile, z, overhead ? 2 : 8), slot: planOutline(tile, 2, p) }
    })
    return { panel: slab(panel, 0, 2), tokens }
  })
  return { shadow: haloOf(base, -9, 2, p), chassis: slab(base, -9, 9), lanes }
}
