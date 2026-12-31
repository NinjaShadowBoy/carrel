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
