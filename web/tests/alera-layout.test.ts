import { describe, expect, it } from 'vitest'
// @ts-expect-error Alera is plain JavaScript, kept as copied
import { aleralay } from '../alera/src/aleralay.js'
// @ts-expect-error Alera is plain JavaScript, kept as copied
import { core } from '../alera/src/build.js'

type Box = { id: string; x: number; y: number; width: number; height: number; children?: Box[] }
type Edge = { from: string; to: string; points: { x: number; y: number }[] }

const leaf = (id: string) => ({ id, width: 80, height: 70 })
const group = (id: string, children: unknown[]) => ({
  id, children, pad: { top: 27, left: 27, bottom: 100, right: 27 }, min: [90, 75],
})
const draw = (down: boolean, children: unknown[], links: string) => {
  const graph = {
    id: 'root', down, node: 90, layer: 70, edgeNode: 21, edge: 15, part: 70, aspect: 2.2, children,
    edges: links.split(' ').filter(Boolean).map(l => ({ from: l.split('>')[0], to: l.split('>')[1] })),
  }
  aleralay(graph).finish()
  return graph as unknown as Box & { edges: Edge[] }
}

function leaves(box: Box): Box[] {
  return box.children ? box.children.flatMap(leaves) : [box]
}

describe.each([['across', false], ['down', true]])('AleraLay, %s', (_, down) => {
  const graph = () => draw(down, [
    leaf('a'), leaf('b'),
    group('g', [leaf('c'), leaf('d'), group('h', [leaf('e'), leaf('f')])]),
    leaf('i'), leaf('alone'),
  ], 'a>c b>c b>d c>e d>f e>i f>i i>a a>g c>c')

  it('keeps boxes apart and inside their group', () => {
    const g = graph(), all = leaves(g)
    for (const [n, p] of all.entries()) for (const q of all.slice(n + 1)) {
      const apart = p.x + p.width <= q.x || q.x + q.width <= p.x || p.y + p.height <= q.y || q.y + q.height <= p.y
      expect(apart, `${p.id} and ${q.id}`).toBe(true)
    }
    const inside = (b: Box) => b.children?.forEach(c => {
      expect(c.x >= b.x && c.y >= b.y && c.x + c.width <= b.x + b.width && c.y + c.height <= b.y + b.height, c.id).toBe(true)
      inside(c)
    })
    inside(g)
  })

  it('draws every line at right angles, around the other boxes', () => {
    const g = graph()
    for (const e of g.edges) {
      expect(e.points.length).toBeGreaterThan(1)
      e.points.slice(1).forEach((b, i) => {
        const a = e.points[i]!
        expect(Math.min(Math.abs(a.x - b.x), Math.abs(a.y - b.y))).toBeLessThan(0.01)
        for (const n of leaves(g)) {
          if (n.id === e.from || n.id === e.to) continue
          const hits = Math.max(a.x, b.x) > n.x && Math.min(a.x, b.x) < n.x + n.width
            && Math.max(a.y, b.y) > n.y && Math.min(a.y, b.y) < n.y + n.height
          expect(hits, `${e.from}>${e.to} through ${n.id}`).toBe(false)
        }
      })
    }
  })

  it('keeps a chain straight, also beside a line that skips ahead', () => {
    const turns = (e: Edge) => e.points.length - 2
    expect(draw(down, ['a', 'b', 'c', 'd'].map(leaf), 'a>b b>c c>d').edges.map(turns)).toEqual([0, 0, 0])
    const skip = draw(down, ['a', 'b', 'c', 'd'].map(leaf), 'a>b b>c c>d a>d a>c')
    expect(skip.edges.slice(0, 3).map(turns)).toEqual([0, 0, 0])
    // A line that skips ahead leaves its row once and comes back once.
    for (const e of skip.edges.slice(3)) expect(turns(e)).toBeLessThanOrEqual(4)
  })

  it('mirrors matching branches around the box they share', () => {
    const middle = (b: Box) => down ? b.x + b.width / 2 : b.y + b.height / 2
    const [a, b, c, d] = draw(down, ['a', 'b', 'c', 'd'].map(leaf), 'a>b a>c b>d c>d').children!.map(middle)
    expect(a).toBeCloseTo((b! + c!) / 2, 1)
    expect(d).toBeCloseTo(a!, 1)
    expect(b!).toBeLessThan(c!)
  })

  it('keeps a place for the text of a line, clear of the boxes', () => {
    const graph = {
      id: 'root', down, node: 90, layer: 70, edgeNode: 21, edge: 15, part: 70, aspect: 2.2,
      children: ['a', 'b', 'c'].map(leaf),
      edges: [{ from: 'a', to: 'b', label: { width: 60, height: 20 } }, { from: 'a', to: 'c', label: { width: 90, height: 20 } }],
    }
    aleralay(graph).finish()
    const g = graph as unknown as Box & { edges: (Edge & { labelAt: { x: number; y: number }; label: { width: number; height: number } })[] }
    for (const e of g.edges) for (const n of leaves(g)) {
      const over = Math.abs(e.labelAt.x - n.x - n.width / 2) < (e.label.width + n.width) / 2 && Math.abs(e.labelAt.y - n.y - n.height / 2) < (e.label.height + n.height) / 2
      expect(over, `text of ${e.from}>${e.to} on ${n.id}`).toBe(false)
    }
  })

  it('never lays one line over another', () => {
    const cases = [graph(), draw(down, 'abcdef'.split('').map(leaf), 'a>b a>c a>d a>e b>f c>f d>f e>f'), draw(down, [leaf('a'), leaf('b')], 'a>b b>a a>b')]
    for (const g of cases) {
      const runs = g.edges.flatMap((e, i) => e.points.slice(1).map((b, k) => ({ i, a: e.points[k]!, b })))
      for (const [n, p] of runs.entries()) for (const q of runs.slice(n + 1)) {
        if (p.i === q.i) continue
        for (const [u, v] of [['x', 'y'], ['y', 'x']] as const) {
          if (Math.max(Math.abs(p.a[v] - p.b[v]), Math.abs(q.a[v] - q.b[v]), Math.abs(p.a[v] - q.a[v])) > 5) continue
          const shared = Math.min(Math.max(p.a[u], p.b[u]), Math.max(q.a[u], q.b[u])) - Math.max(Math.min(p.a[u], p.b[u]), Math.min(q.a[u], q.b[u]))
          expect(shared, `lines ${p.i} and ${q.i}`).toBeLessThan(5)
        }
      }
    }
  })

  it('gives the same drawing every time', () => {
    expect(JSON.stringify(graph())).toBe(JSON.stringify(graph()))
  })

  it('accepts empty and unconnected diagrams, and a line from a group to its own box', () => {
    expect(draw(down, [], '').edges).toEqual([])
    expect(draw(down, [group('g', [])], '').width).toBeGreaterThan(0)
    expect(draw(down, [group('g', [leaf('a')])], 'g>a').edges[0]!.points.length).toBeGreaterThan(1)
  })
})

it('works once its files are joined into one script, as in the frame', async () => {
  const Core = new Function(`${core()};return Core`)()
  const source = '@startuml\nactor User as u\n[Web] as w\ndatabase DB as d\nu -> w\nw -> d\n@enduml'
  const { ir, error } = await Core.compile(Core.extract(source)[0], { LOGOS: {}, include: () => null })
  expect(error).toBeUndefined()
  expect(ir.edges.map((e: { path: unknown[] }) => e.path.length > 1)).toEqual([true, true])
})
