// Places the parts of an anatomy block on one floor and builds their solids.
import { boxCorners, extrude, haloOf, iso, lineOnTop, pathOf, planOutline, roundedPlan, slabOf, type Flat, type Plan, type Plane, type Point3, type Projection, type SolidPaths } from './iso'
import type { AnatomyModel, Link, Part } from './model'

const PITCH_X = 178
const PITCH_Y = 290
/** Floor kept free in front of a part for its name. */
const NAME = 64
const HEIGHT = 66
const SIZE: Record<Part['kind'], [number, number]> = {
  stack: [54, 44], queue: [104, 34], tank: [62, 50], disk: [58, 58], server: [66, 48], chip: [68, 58], block: [70, 50],
}

/** How tall each kind stands: a tall part hides the floor behind it. */
const TALL: Record<Part['kind'], number> = { stack: 66, queue: 27, tank: HEIGHT, disk: 48, server: 54, chip: 17, block: 34 }

export interface Piece { paths: SolidPaths; paint?: boolean }
export interface DrawnPart {
  part: Part
  /** Always there. */
  body: Piece[]
  /** Countable pieces: the first `value` of them are shown. */
  tokens: SolidPaths[]
  /** Outline of a tank, drawn over its content. */
  glass: string
  lamps: string[]
  floor: string
  name: Flat
}
export interface DrawnLink { link: Link; line: string; head: string; label: Flat; anchor: 'start' | 'middle' | 'end' }
export interface Scene {
  viewBox: string
  width: number
  floor: SolidPaths
  shadow: string
  parts: DrawnPart[]
  links: DrawnLink[]
  /** Content of a tank filled to `share` (0 to 1). */
  fill: (part: Part, share: number) => SolidPaths | null
}

const planOf = (part: Part): Plan => {
  const [w, d] = SIZE[part.kind]
  return { x: part.col * PITCH_X - w / 2, y: part.row * PITCH_Y - d / 2, w, d, r: part.kind === 'disk' ? w / 2 : 5 }
}

/** Where a line from the middle of `plan` towards `to` leaves the part. */
function leave(part: Part, to: Plane): Plane {
  const plan = planOf(part)
  const from: Plane = [plan.x + plan.w / 2, plan.y + plan.d / 2]
  const [dx, dy] = [to[0] - from[0], to[1] - from[1]]
  const gap = 7
  const tx = dx ? (plan.w / 2 + gap) / Math.abs(dx) : Infinity
  const ty = dy ? (plan.d / 2 + (dy > 0 ? NAME : Math.max(gap, TALL[part.kind] * 1.5))) / Math.abs(dy) : Infinity
  const t = Math.min(tx, ty, .45)
  return [from[0] + dx * t, from[1] + dy * t]
}

export function drawScene(model: AnatomyModel): Scene {
  const p: Projection = { origin: [0, 0], scale: .8, azimuth: 76, elevation: 35 }
  const slab = (plan: Plan, z: number, h: number, bevel = .7) => slabOf(plan, z, h, p, 6, bevel)
  const cols = model.parts.map(q => q.col)
  const rows = model.parts.map(q => q.row)
  const base: Plan = {
    x: Math.min(...cols) * PITCH_X - 84,
    y: Math.min(...rows) * PITCH_Y - 48,
    w: (Math.max(...cols) - Math.min(...cols)) * PITCH_X + 168,
    d: (Math.max(...rows) - Math.min(...rows)) * PITCH_Y + 48 + 50 + NAME,
    r: 10,
  }

  const front = (plan: Plan, x: number, z: number, w: number, h: number) => pathOf(
    ([[x, z], [x + w, z], [x + w, z + h], [x, z + h]] as Plane[]).map(([a, b]) => iso([plan.x + a, plan.y + plan.d, b], p)), true)

  const parts = model.parts.map((part): DrawnPart => {
    const plan = planOf(part)
    const { x, y, w, d } = plan
    const drawn: DrawnPart = {
      part, body: [], tokens: [], glass: '', lamps: [],
      floor: planOutline({ x: x - 7, y: y - 7, w: w + 14, d: d + 14, r: plan.r + 6 }, 0, p),
      name: iso([x + w / 2, y + d + 8, 0], p),
    }
    if (part.kind === 'stack') {
      drawn.body.push({ paths: slab(plan, 0, 3) })
      drawn.tokens = Array.from({ length: 12 }, (_, i) => slab({ x: x + 5, y: y + 5, w: w - 10, d: d - 10, r: 4 }, 3 + i * 5.2, 4.6))
    } else if (part.kind === 'queue') {
      drawn.body.push({ paths: slab(plan, 0, 3) })
      drawn.tokens = Array.from({ length: 12 }, (_, i) => slab({ x: x + w - 10.5 - i * 8, y: y + 6, w: 6, d: d - 12, r: 1.5 }, 3, 24, .4))
    } else if (part.kind === 'tank') {
      drawn.body.push({ paths: slab(plan, 0, 3) })
      const glass = slab({ x: x + 4, y: y + 4, w: w - 8, d: d - 8, r: 5 }, 3, HEIGHT - 3)
      drawn.glass = glass.outline + glass.crease
    } else if (part.kind === 'disk') {
      for (let i = 0; i < 3; i++) drawn.body.push({ paths: extrude(roundedPlan(plan, 10), i * 17, 14, p), paint: true })
    } else if (part.kind === 'server') {
      for (let i = 0; i < 3; i++) {
        drawn.body.push({ paths: slab(plan, i * 19, 16), paint: i === 2 })
        drawn.lamps.push(front(plan, 8, i * 19 + 6, 5, 4), front(plan, 17, i * 19 + 6, 5, 4))
      }
    } else if (part.kind === 'chip') {
      for (let i = 0; i < 5; i++) {
        drawn.body.push({ paths: slab({ x: x + 8 + i * 11.5, y, w: 5, d, r: 0 }, 1, 3, 0) })
        drawn.body.push({ paths: slab({ x, y: y + 6 + i * 10, w, d: 5, r: 0 }, 1, 3, 0) })
      }
      drawn.body.push({ paths: slab({ x: x + 6, y: y + 6, w: w - 12, d: d - 12, r: 4 }, 2, 10) })
      drawn.body.push({ paths: slab({ x: x + 18, y: y + 16, w: w - 36, d: d - 32, r: 3 }, 12, 5), paint: true })
    } else {
      drawn.body.push({ paths: slab(plan, 0, 34), paint: true })
    }
    return drawn
  })

  const links = model.links.map((link): DrawnLink => {
    const a = model.parts.find(q => q.id === link.from)!
    const b = model.parts.find(q => q.id === link.to)!
    const middle = (q: Part): Plane => [q.col * PITCH_X, q.row * PITCH_Y]
    let start = leave(a, middle(b))
    let end = leave(b, middle(a))
    const length = Math.hypot(end[0] - start[0], end[1] - start[1]) || 1
    const [ux, uy] = [(end[0] - start[0]) / length, (end[1] - start[1]) / length]
    // A request and its answer run side by side.
    const answered = model.links.some(l => l.from === link.to && l.to === link.from)
    if (answered) {
      const aside = ([px, py]: Plane): Plane => [px - uy * 11, py + ux * 11]
      start = aside(start)
      end = aside(end)
    }
    const neck: Plane = [end[0] - ux * 11, end[1] - uy * 11]
    const flat = (q: Plane) => iso([q[0], q[1], 0], p)
    const mid = flat([(start[0] + end[0]) / 2, (start[1] + end[1]) / 2])
    // Next to a line that runs down the page, above one that runs across it.
    const down = Math.abs(uy) > Math.abs(ux)
    return {
      link,
      anchor: !down ? 'middle' : answered && uy > 0 ? 'end' : 'start',
      line: lineOnTop(start, neck, 0, p),
      head: pathOf([flat(end), flat([neck[0] - uy * 6, neck[1] + ux * 6]), flat([neck[0] + uy * 6, neck[1] - ux * 6])], true),
      label: down
        ? [mid[0] + (answered && uy > 0 ? -9 : 9), mid[1] + 3]
        : [mid[0], answered && ux > 0 ? mid[1] + 18 : mid[1] - 8 - 12 * (wrap(link.label, 14).length - 1)],
    }
  })

  const corners: Point3[] = [...boxCorners(base, -8, 0), ...model.parts.flatMap(q => boxCorners(planOf(q), 0, HEIGHT))]
  const flat = corners.map(c => iso(c, p))
  const pad = 14
  const left = Math.min(...flat.map(c => c[0])) - pad
  const top = Math.min(...flat.map(c => c[1])) - pad
  const width = Math.max(...flat.map(c => c[0])) + pad - left
  const height = Math.max(...flat.map(c => c[1])) + pad + 6 - top
  return {
    viewBox: [left, top, width, height].map(n => Math.round(n)).join(' '),
    width: Math.round(width),
    floor: slab(base, -8, 8),
    shadow: haloOf(base, -14, 3, p),
    // Far parts first, so that near ones stand in front of them.
    parts: [...parts].sort((a, b) => a.part.row - b.part.row || a.part.col - b.part.col),
    links,
    fill: (part, share) => {
      if (part.kind !== 'tank' || share <= 0) return null
      const { x, y, w, d } = planOf(part)
      return slab({ x: x + 6, y: y + 6, w: w - 12, d: d - 12, r: 4 }, 3, Math.max(2, Math.min(1, share) * (HEIGHT - 6)))
    },
  }
}

/** Breaks a name into at most two short lines at a space. */
export function wrap(text: string, most = 17): string[] {
  if (text.length <= most) return [text]
  const spaces = [...text.matchAll(/\s/g)].map(m => m.index)
  if (!spaces.length) return [text]
  const at = spaces.reduce((best, i) => Math.abs(i - text.length / 2) < Math.abs(best - text.length / 2) ? i : best)
  return [text.slice(0, at), text.slice(at + 1)]
}
