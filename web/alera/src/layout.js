import { CATALOG, CATEGORIES } from './catalog.js';

// Places the elements on the floor and draws the paths of the cables around them (Eclipse Layout Kernel).
const K = 50, LABEL = .085;
// Lines that go back to an earlier element would push people and entry points to the far end: they are laid out reversed
function backwards(ir) {
  const out = new Map(), into = new Map();
  ir.edges.forEach((e, i) => { (out.get(e.from) || out.set(e.from, []).get(e.from)).push([e.to, i]); into.set(e.to, (into.get(e.to) || 0) + 1); });
  const people = new Set(CATEGORIES[0].ids), ids = [...ir.nodes, ...ir.groups].map((n, i) => [n.id, people.has(n.model) ? 0 : into.get(n.id) ? 2 : 1, i]).sort((a, b) => a[1] - b[1] || a[2] - b[2]).map(x => x[0]), mark = new Map(), back = new Set();
  const visit = id => { const stack = [[id, 0]]; mark.set(id, 1); while (stack.length) { const s = stack.at(-1), L = out.get(s[0]) || []; if (s[1] >= L.length) { mark.set(s[0], 2); stack.pop(); continue; } const [to, i] = L[s[1]++]; if (mark.get(to) == 1 && to != s[0]) back.add(i); else if (!mark.has(to)) { mark.set(to, 1); stack.push([to, 0]); } } };
  for (const id of ids) if (!mark.has(id)) visit(id); return back;
}
export async function layoutArch(ir, ELK) {
  const back = backwards(ir);
  const elk = new ELK(), kids = new Map([[null, []]]);
  for (const g of ir.groups) kids.set(g.id, []);
  for (const g of ir.groups) (kids.get(g.parent) || kids.get(null)).push(g); for (const n of ir.nodes) (kids.get(n.parent) || kids.get(null)).push(n);
  const isGroup = new Set(ir.groups.map(g => g.id)), many = ir.nodes.length > 24;
  const size = n => { const c = CATALOG[n.model]; return [c.w * (n.scale || 1) + .3, c.d * (n.scale || 1) + .3]; };
  const run = async dir => {
    const gap = (dir == 'RIGHT' ? [1.95, 1.45] : [1.25, 2]).map(x => x * (ir.spacing || 1));
    const opts = { 'elk.algorithm': 'layered', 'elk.direction': dir, 'elk.hierarchyHandling': 'INCLUDE_CHILDREN', 'elk.edgeRouting': 'ORTHOGONAL', 'elk.json.edgeCoords': 'ROOT', 'elk.json.shapeCoords': 'ROOT',
      'elk.layered.nodePlacement.strategy': 'NETWORK_SIMPLEX', 'elk.aspectRatio': '2.2',
      'elk.spacing.nodeNode': gap[0] * K, 'elk.layered.spacing.nodeNodeBetweenLayers': gap[1] * K, 'elk.spacing.edgeNode': .42 * K, 'elk.layered.spacing.edgeNodeBetweenLayers': .42 * K, 'elk.spacing.edgeEdge': .3 * K, 'elk.layered.spacing.edgeEdgeBetweenLayers': .3 * K, 'elk.spacing.componentComponent': 1.4 * K };
    const box = id => kids.get(id).map(n => isGroup.has(n.id)
      ? { id: n.id, layoutOptions: { ...opts, 'elk.padding': `[top=${.55 * K},left=${.55 * K},bottom=${(n.label ? 2 : 1.2) * K},right=${.55 * K}]`, 'elk.nodeSize.constraints': 'MINIMUM_SIZE', 'elk.nodeSize.minimum': `(${Math.min(9, (n.label || '').length * .17 + .8) * K},${1.5 * K})` }, children: box(n.id) }
      : { id: n.id, width: Math.max(size(n)[0], Math.min(2.5, many ? 0 : n.label.length * LABEL)) * K, height: size(n)[1] * K });
    const g = await elk.layout({ id: '\u0000root', layoutOptions: { ...opts, ...(ir.groups.length ? {} : { 'elk.layered.considerModelOrder.strategy': 'NODES_AND_EDGES' }), 'elk.padding': '[top=0,left=0,bottom=0,right=0]' }, children: box(null), edges: ir.edges.map((e, i) => ({ id: 'e' + i, sources: [back.has(i) ? e.to : e.from], targets: [back.has(i) ? e.from : e.to] })) });
    return { g, dir, w: g.width / K, d: g.height / K };
  };
  // two arrangements: one for a wide screen, one for a phone held upright
  const view = (r, a) => { const w = r.w + 1.5, h = (r.d + 1) * .72 + 1.7; return Math.min(a / w, 1 / h) * (ir.hint == r.dir ? 1.12 : 1); }, best = (L, a) => L.reduce((x, y) => view(y, a) > view(x, a) ? y : x);
  const L = ir.direction ? [await run(ir.direction)] : [await run('RIGHT'), await run('DOWN')], wide = best(L, 1.85), tall = best(L, .62), f = x => Math.round(x * 1000) / 1000;
  Object.assign(ir, place(wide)); if (tall != wide) ir.tall = place(tall); return ir;

  function place(r) {
    const at = {}, ox = r.w / 2, oz = r.d / 2, walk = (n, d) => { for (const c of n.children || []) { at[c.id] = { x: c.x / K - ox, z: c.y / K - oz, w: c.width / K, d: c.height / K, depth: d }; walk(c, d + 1); } }; walk(r.g, 0);
    const nodes = ir.nodes.map(n => { const p = at[n.id], [w, d] = size(n); return { ...n, x: f(p.x + p.w / 2), z: f(p.z + p.d / 2), w: f(w), d: f(d), slot: f(p.w), depth: p.depth }; });
    const groups = ir.groups.map(g => { const p = at[g.id]; return { ...g, x: f(p.x), z: f(p.z), w: f(p.w), d: f(p.d), depth: p.depth }; });
    const paths = {}, near = new Map(nodes.map(n => [n.id, n])); for (const e of r.g.edges || []) paths[e.id] = e;
    const edges = ir.edges.map((e, i) => {
      const s = paths['e' + i]?.sections?.[0]; if (!s) return e; const pts = [s.startPoint, ...(s.bendPoints || []), s.endPoint].map(p => [f(p.x / K - ox), f(p.y / K - oz)]); if (back.has(i)) pts.reverse();
      // the place kept for a long name is wider than the model: bring the cable to the model itself
      for (const [id, a, b] of [[e.from, 0, 1], [e.to, pts.length - 1, pts.length - 2]]) { const n = near.get(id); if (n && Math.abs(pts[a][1] - pts[b][1]) < .01 && n.slot > n.w) pts[a] = [f(n.x + Math.sign(pts[a][0] - n.x) * n.w / 2), pts[a][1]]; else if (n && Math.abs(pts[a][0] - pts[b][0]) < .01 && Math.abs(pts[a][0] - n.x) > n.w / 2 - .1) { const x = f(n.x + Math.sign(pts[a][0] - n.x) * (n.w / 2 - .2)), z = pts[a][1]; const m = f(z + Math.sign(pts[b][1] - z) * .25); pts.splice(a ? pts.length - 1 : 0, 1, ...(a ? [[pts[a][0], m], [x, m], [x, z]] : [[x, z], [x, m], [pts[a][0], m]])); } }
      return { ...e, path: pts };
    });
    return { nodes, groups, edges, size: [f(r.w), f(r.d)], dir: r.dir };
  }
}
