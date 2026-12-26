// Butler's third dimension. Joints and markings are points in space, turned and
// then projected, so one drawing holds up from any side. x is right, y is down,
// z comes toward the learner.
export interface Point { x: number; y: number; z: number }
/** Radians: yaw turns left and right, pitch tips toward the learner, roll tilts. */
export interface Turn { yaw: number; pitch: number; roll?: number }

export const point = (x: number, y: number, z = 0): Point => ({ x, y, z })
export const mix = (a: Point, b: Point, u: number) => point(a.x + (b.x - a.x) * u, a.y + (b.y - a.y) * u, a.z + (b.z - a.z) * u)
export const distance = (a: Point, b: Point) => Math.hypot(b.x - a.x, b.y - a.y, b.z - a.z)

export function rotate(p: Point, { yaw, pitch, roll = 0 }: Turn): Point {
  const x1 = p.x * Math.cos(yaw) + p.z * Math.sin(yaw), z1 = p.z * Math.cos(yaw) - p.x * Math.sin(yaw)
  const y1 = p.y * Math.cos(pitch) + z1 * Math.sin(pitch), z2 = z1 * Math.cos(pitch) - p.y * Math.sin(pitch)
  return point(x1 * Math.cos(roll) - y1 * Math.sin(roll), x1 * Math.sin(roll) + y1 * Math.cos(roll), z2)
}

/** How much nearer things grow. */
export const nearness = (z: number) => 1 + z * .0022

/**
 * Where the middle joint of an arm or leg goes. `bend` is the way it folds; a
 * reach past full length stretches both halves a little, as rubber would.
 */
export function joint(from: Point, to: Point, half: number, bend: Point): Point {
  const far = distance(from, to) || 1
  const length = Math.max(half, far / 1.97)
  const dir = point((to.x - from.x) / far, (to.y - from.y) / far, (to.z - from.z) / far)
  const along = bend.x * dir.x + bend.y * dir.y + bend.z * dir.z
  const out = point(bend.x - along * dir.x, bend.y - along * dir.y, bend.z - along * dir.z)
  const size = Math.hypot(out.x, out.y, out.z) || 1
  const high = Math.sqrt(Math.max(0, length ** 2 - (far / 2) ** 2)) / size
  const mid = mix(from, to, .5)
  return point(mid.x + out.x * high, mid.y + out.y * high, mid.z + out.z * high)
}

type Place = (x: number, y: number) => Point

const PIECES = 5 // per curve
const NEAR = .01 // to measure which way a curve runs
type Command = [name: string, numbers: number[]]
const parsed = new Map<string, Command[]>() // the same few drawings, every frame

function commands(d: string) {
  let list = parsed.get(d)
  if (!list) {
    list = [...d.matchAll(/([MLCZ])([^MLCZ]*)/g)].map(([, name, rest]) => [name!, (rest!.match(/-?\d*\.?\d+/g) ?? []).map(Number)])
    parsed.set(d, list)
  }
  return list
}

/** Wraps a flat drawing (absolute M, L, C and Z only) onto a surface. */
export function wrap(d: string, place: Place): Path2D {
  const path = new Path2D()
  let n0: [number, number] = [0, 0] // where the pen is, before wrapping
  for (const [command, n] of commands(d)) {
    const at = (i: number) => place(n[i]!, n[i + 1]!)
    if (command === 'Z') path.closePath()
    else if (command === 'M') { const a = at(0); path.moveTo(a.x, a.y) }
    else if (command === 'L') for (let i = 0; i < n.length; i += 2) { const a = at(i); path.lineTo(a.x, a.y) }
    else for (let i = 0; i < n.length; i += 6) {
      // Follows the surface all along; bending only its handles would leave kinks.
      const [x0, y0] = n0, mixed = (u: number, a: number, b: number, c: number, d: number) => {
        const v = 1 - u
        return v ** 3 * a + 3 * v * v * u * b + 3 * v * u * u * c + u ** 3 * d
      }
      const on = (u: number) => place(mixed(u, x0, n[i]!, n[i + 2]!, n[i + 4]!), mixed(u, y0, n[i + 1]!, n[i + 3]!, n[i + 5]!))
      for (let k = 0, a = on(0); k < PIECES; k++) {
        const from = k / PIECES, to = (k + 1) / PIECES
        const out = on(from + NEAR), into = on(to - NEAR), z = on(to), reach = 1 / PIECES / 3 / NEAR
        path.bezierCurveTo(a.x + (out.x - a.x) * reach, a.y + (out.y - a.y) * reach, z.x + (into.x - z.x) * reach, z.y + (into.y - z.y) * reach, z.x, z.y)
        a = z
      }
      n0 = [n[i + 4]!, n[i + 5]!]
    }
    if (command === 'M' || command === 'L') n0 = n.slice(-2) as [number, number]
  }
  return path
}

/** Lays a small drawing flat against a surface at (x, y), foreshortened with it. */
export function decal(c: CanvasRenderingContext2D, place: Place, x: number, y: number, draw: () => void) {
  const o = place(x, y), r = place(x + 2, y), l = place(x - 2, y), d = place(x, y + 2), u = place(x, y - 2)
  c.save()
  c.transform((r.x - l.x) / 4, (r.y - l.y) / 4, (d.x - u.x) / 4, (d.y - u.y) / 4, o.x, o.y)
  draw()
  c.restore()
}
