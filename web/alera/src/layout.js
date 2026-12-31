import { CATALOG, CATEGORIES } from './catalog.js';
import { aleralay } from './aleralay.js';

// Places the elements on the floor and draws the paths of the cables around them (AleraLay).
const K = 50, LABEL = .085;
// Lines that go back to an earlier element would push people and entry points to the far end: they are laid out reversed
function backwards(ir) {
  const out = new Map(), into = new Map();
  ir.edges.forEach((e, i) => { (out.get(e.from) || out.set(e.from, []).get(e.from)).push([e.to, i]); into.set(e.to, (into.get(e.to) || 0) + 1); });
  const people = new Set(CATEGORIES[0].ids), ids = [...ir.nodes, ...ir.groups].map((n, i) => [n.id, people.has(n.model) ? 0 : into.get(n.id) ? 2 : 1, i]).sort((a, b) => a[1] - b[1] || a[2] - b[2]).map(x => x[0]), mark = new Map(), back = new Set();
  const visit = id => { const stack = [[id, 0]]; mark.set(id, 1); while (stack.length) { const s = stack.at(-1), L = out.get(s[0]) || []; if (s[1] >= L.length) { mark.set(s[0], 2); stack.pop(); continue; } const [to, i] = L[s[1]++]; if (mark.get(to) == 1 && to != s[0]) back.add(i); else if (!mark.has(to)) { mark.set(to, 1); stack.push([to, 0]); } } };
  for (const id of ids) if (!mark.has(id)) visit(id); return back;
}
// How many models end up under the label of another element, seen from the usual camera in a
// figure of about 900 by 560. A label is as wide on the screen whatever the size of the scene.
function hidden(nodes) {
  const L = nodes.map(n => ({ n, wide: n.quiet || !n.label ? 0 : Math.max(n.label.length * 7, Math.min(34, n.tech.length) * 6) + 20, high: n.tech ? 40 : 25 }));
  return (graph, box) => {
    const px = Math.min(872 / (graph.width / K + 1.5), 418 / ((graph.height / K + 1) * .72 + 1.7)) / K; let sum = 0;
    for (const a of L) {
      if (!a.wide) continue; const p = box.get(a.n.id); if (!p) continue; const w = a.wide / px / 2, tall = a.high / px / .72, x = p.x + p.width / 2;
      // the name goes under its model or above it, wherever it hides less
      const under = p.y + p.height, over = p.y + p.height * .15 - 1.1 * K - tall; let low = 0, high = .15;
      for (const b of L) {
        if (a == b) continue; const q = box.get(b.n.id); if (!q) continue; const m = Math.min(q.width, 1.6 * K) * .35, c = q.x + q.width / 2, y0 = q.y + q.height * .15 - 1.1 * K, y1 = q.y + q.height * .85;
        const across = Math.min(x + w, c + m) - Math.max(x - w, c - m); if (across <= 0) continue; const part = across / (2 * m * (y1 - y0));
        low += Math.max(0, Math.min(under + tall, y1) - Math.max(under, y0)) * part; high += Math.max(0, Math.min(over + tall, y1) - Math.max(over, y0)) * part;
      }
      sum += Math.min(low, high) * (1 - CROWD) + low * CROWD;
    }
    return sum * HIDE;
  };
}
const HIDE = 9, CROWD = .4; // even with a way out, names packed together get in each other's way
export function layoutArch(ir) {
  const back = backwards(ir);
  const kids = new Map([[null, []]]);
  for (const g of ir.groups) kids.set(g.id, []);
  for (const g of ir.groups) (kids.get(g.parent) || kids.get(null)).push(g); for (const n of ir.nodes) (kids.get(n.parent) || kids.get(null)).push(n);
  const isGroup = new Set(ir.groups.map(g => g.id)), many = ir.nodes.length > 24;
  const size = n => { const c = CATALOG[n.model]; return [c.w * (n.scale || 1) + .3, c.d * (n.scale || 1) + .3]; };
  const penalty = hidden(ir.nodes), run = dir => {
    const gap = (dir == 'RIGHT' ? [1.95, 1.45] : [1.25, 2]).map(x => x * (ir.spacing || 1));
    const space = { down: dir == 'DOWN', aspect: 2.2, node: gap[0] * K, layer: gap[1] * K, edgeNode: .42 * K, edge: .3 * K, part: 1.4 * K, penalty, mode: ir.arrange, curved: ir.curved };
    // Room for the text of a connection only if the page always shows it.
    const text = e => ir.look?.links == 'all' && (e.label || e.tech) ? { width: Math.min(4, [e.label, e.tech].filter(Boolean).join(' ').length * .13 + .4) * K, height: .5 * K } : undefined;
    const box = id => kids.get(id).map(n => isGroup.has(n.id)
      ? { id: n.id, pad: { top: .55 * K, left: .55 * K, bottom: (n.label ? 2 : 1.2) * K, right: .55 * K }, min: [Math.min(9, (n.label || '').length * .17 + .8) * K, 1.5 * K], children: box(n.id) }
      : { id: n.id, core: size(n)[0] * K, width: Math.max(size(n)[0], Math.min(2.5, many ? 0 : n.label.length * LABEL)) * K, height: size(n)[1] * K });
    const g = { ...space, id: '\u0000root', children: box(null), edges: ir.edges.map((e, i) => back.has(i) ? { from: e.to, to: e.from, fromAt: e.toAt, toAt: e.fromAt, label: text(e) } : { from: e.from, to: e.to, fromAt: e.fromAt, toAt: e.toAt, label: text(e) }) }, plan = aleralay(g);
    return { g, dir, w: plan.width / K, d: plan.height / K, finish: plan.finish };
  };
  // two arrangements: one for a wide screen, one for a phone held upright
  const view = (r, a) => { const w = r.w + 1.5, h = (r.d + 1) * .72 + 1.7; return Math.min(a / w, 1 / h) * (ir.hint == r.dir ? 1.12 : 1); }, best = (L, a) => L.reduce((x, y) => view(y, a) > view(x, a) ? y : x);
  const free = ir.arrange == 'radial' || ir.arrange == 'force', L = ir.direction || free ? [run(ir.direction || 'RIGHT')] : [run('RIGHT'), run('DOWN')], wide = ir.look?.links == 'all' && ir.edges.length > 6 && ir.hint != 'DOWN' ? L[0] : best(L, 1.85), tall = best(L, .62), f = x => Math.round(x * 1000) / 1000;
  Object.assign(ir, place(wide));
  // Drawn only if someone asks: a phone held upright, or a page written to a file.
  let kept; if (tall != wide) Object.defineProperty(ir, 'tall', { enumerable: true, configurable: true, get: () => kept ||= place(tall) }); return ir;

  function place(r) {
    r.finish(); r.w = r.g.width / K; r.d = r.g.height / K;
    const at = {}, ox = r.w / 2, oz = r.d / 2, walk = (n, d) => { for (const c of n.children || []) { at[c.id] = { x: c.x / K - ox, z: c.y / K - oz, w: c.width / K, d: c.height / K, depth: d }; walk(c, d + 1); } }; walk(r.g, 0);
    const nodes = ir.nodes.map(n => { const p = at[n.id], [w, d] = size(n); return { ...n, x: f(p.x + p.w / 2), z: f(p.z + p.d / 2), w: f(w), d: f(d), slot: f(p.w), depth: p.depth }; });
    const groups = ir.groups.map(g => { const p = at[g.id]; return { ...g, x: f(p.x), z: f(p.z), w: f(p.w), d: f(p.d), depth: p.depth }; });
    const near = new Map(nodes.map(n => [n.id, n]));
    const edges = ir.edges.map((e, i) => {
      const pts = r.g.edges[i].points.map(p => [f(p.x / K - ox), f(p.y / K - oz)]); if (back.has(i)) pts.reverse();
      // the place kept for a long name is wider than the model: bring the cable to the model itself
      for (const [id, a, b] of [[e.from, 0, 1], [e.to, pts.length - 1, pts.length - 2]]) { const n = near.get(id); if (n && Math.abs(pts[a][1] - pts[b][1]) < .01 && Math.abs(pts[a][0] - n.x) > n.w / 2) pts[a] = [f(n.x + Math.sign(pts[a][0] - n.x) * n.w / 2), pts[a][1]]; }
      const at = r.g.edges[i].labelAt; return { ...e, path: pts, ...(at ? { labelAt: [f(at.x / K - ox), f(at.y / K - oz)] } : {}) };
    });
    return { nodes, groups, edges, size: [f(r.w), f(r.d)], dir: r.dir };
  }
}
