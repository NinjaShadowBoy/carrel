// AleraLay: arranges nested boxes in columns along the flow and draws right-angled lines
// between them. One planned pass, after the general Sugiyama method: break cycles, give
// every box a column, order the columns, balance the rows, then give each line a track of
// its own between two columns. The same input always gives the same drawing.
//
// graph: { down, node, layer, edgeNode, edge, part, aspect, children, edges, mode, curved }.
// The five distances are between boxes, between columns, from line to box, between lines
// and between unconnected parts. mode is layered (default), tree, radial or force.
// A box is { id, width, height, core }, where core is how wide its visible part is if
// narrower. A group is { id, children, pad: { top, left, bottom, right }, min: [w, h] }.
// An edge is { from, to, label: { width, height }, fromAt, toAt }; the last two fix where the
// line meets the box: { side: 'left' | 'right' | 'top' | 'bottom', at: 0 to 1 }.
// penalty(graph, boxes), if given, adds to the score of an arrangement; lower is better.
// Afterwards every box has x, y, width and height, every edge points, and every edge with
// a label labelAt, the middle of the place kept for it. All count from the top left.
export function aleralay(graph) {
  const S = graph, box = new Map(), parent = new Map();
  (function index(b) { box.set(b.id, b); for (const c of b.children || []) { parent.set(c.id, b); index(c); } })(graph);
  const edges = (graph.edges || []).filter(e => box.has(e.from) && box.has(e.to));
  for (const e of graph.edges || []) { e.points = []; delete e.labelAt; }
  const X = { S, box, parent, edges, chain: b => { const a = [b]; while (parent.has(a[0].id)) a.unshift(parent.get(a[0].id)); return a; } };
  const free = graph.mode == 'radial' || graph.mode == 'force';
  const plan = free ? spread(graph, X) : arrange(graph, X);
  graph.width = Math.max(plan.w, 1); graph.height = Math.max(plan.h, 1); graph.x = graph.y = 0;
  (function absolute(b, x, y) { for (const c of b.children || []) { c.x += x; c.y += y; absolute(c, c.x, c.y); } })(graph, 0, 0);
  // Lines were drawn relative to the group that holds them.
  for (const e of edges) { const o = e.home; delete e.home; if (!o || o == graph) continue; for (const p of [...e.points, ...(e.labelAt ? [e.labelAt] : [])]) { p.x += o.x; p.y += o.y; } }
  for (const e of edges) if (!e.points.length || e.from == e.to) simple(e, X);
  if (graph.curved) for (const e of edges) e.points = curve(e.points);
  fit(graph, box);
  return { width: graph.width, height: graph.height, finish: () => graph };
}

// ---- parts: what is connected is arranged together, the rest is packed beside it

// Arranges the inside of one group. Its children get x and y relative to it.
function arrange(home, X) {
  const { S } = X, list = home.children || [], inside = new Map();
  for (const c of list) (function mark(b) { inside.set(b.id, c); for (const k of b.children || []) mark(k); })(c);
  // Which children are tied together, by a line between them or between things inside them.
  const root = new Map(list.map(c => [c, c])), find = c => { while (root.get(c) != c) c = root.get(c); return c; }, tied = new Set(), mine = [];
  for (const e of X.edges) {
    const a = inside.get(e.from), b = inside.get(e.to); if (!a || !b || a == b) continue;
    tied.add(a).add(b); mine.push([e, a]); const p = find(a), q = find(b); if (p != q) root.set(list.indexOf(p) < list.indexOf(q) ? q : p, list.indexOf(p) < list.indexOf(q) ? p : q);
  }
  const parts = new Map(); for (const c of list) if (tied.has(c)) (parts.get(find(c)) || parts.set(find(c), []).get(find(c))).push(c);
  const blocks = [], single = [];
  for (const c of list) {
    if (parts.has(c)) { const part = parts.get(c); blocks.push(compound(part, mine.filter(([, a]) => find(a) == c).map(x => x[0]), home, X)); }
    else if (!tied.has(c)) { close(c, X); single.push(c); }
  }
  if (single.length) blocks.push(grid(single, S));
  return pack(blocks, S);
}

// Gives a group that no line enters its size, as if it were a plain box.
function close(b, X) {
  if (!b.children) return;
  const p = { top: 0, left: 0, bottom: 0, right: 0, ...b.pad }, min = b.min || [0, 0], r = arrange(b, X);
  b.width = Math.max(r.w + p.left + p.right, min[0]); b.height = Math.max(r.h + p.top + p.bottom, min[1]);
  const dx = p.left + (b.width - r.w - p.left - p.right) / 2, dy = p.top + (b.height - r.h - p.top - p.bottom) / 2;
  for (const c of b.children) { c.x += dx; c.y += dy; }
  for (const e of X.edges) if (e.home == b) for (const q of [...e.points, ...(e.labelAt ? [e.labelAt] : [])]) { q.x += dx; q.y += dy; }
}

// A block is { w, h, move(dx, dy) }.
function grid(list, S) {
  const n = list.length, gx = S.down ? S.node : S.layer, gy = S.down ? S.layer : S.node; let best = null;
  for (let cols = 1; cols <= n; cols++) {
    const W = Array(cols).fill(0), H = Array(Math.ceil(n / cols)).fill(0);
    list.forEach((c, i) => { W[i % cols] = Math.max(W[i % cols], c.width); H[Math.floor(i / cols)] = Math.max(H[Math.floor(i / cols)], c.height); });
    const w = W.reduce((a, b) => a + b, gx * (cols - 1)), h = H.reduce((a, b) => a + b, gy * (H.length - 1));
    // Prefer full rows: a last row with one lonely box looks unfinished.
    const score = Math.max(w / S.aspect, h) * (1 + (cols * H.length - n) / n * .3); if (!best || score < best.score - .01) best = { score, cols, W, H, w, h };
  }
  const { cols, W, H, w, h } = best, sum = (a, i, g) => a.slice(0, i).reduce((x, y) => x + y + g, 0);
  list.forEach((c, i) => { const col = i % cols, row = Math.floor(i / cols); c.x = sum(W, col, gx) + (W[col] - c.width) / 2; c.y = sum(H, row, gy) + (H[row] - c.height) / 2; });
  return { w, h, move(dx, dy) { for (const c of list) { c.x += dx; c.y += dy; } } };
}
function pack(blocks, S) {
  if (!blocks.length) return { w: 0, h: 0 };
  let best = null; const g = S.part;
  for (const list of blocks.length > 2 ? [blocks, [...blocks].sort((a, b) => b.h - a.h)] : [blocks]) for (const limit of new Set(list.map((_, i) => list.slice(0, i + 1).reduce((s, b) => s + b.w + g, -g)))) {
    let x = 0, y = 0, row = 0, w = 0; const at = [];
    for (const b of list) { if (x && x + b.w > limit + .01) { y += row + g; x = 0; row = 0; } at.push([b, x, y]); x += b.w + g; row = Math.max(row, b.h); w = Math.max(w, x - g); }
    const h = y + row, score = Math.max(w / S.aspect, h) + Math.sqrt(w * h) * .2; if (!best || score < best.score - .01) best = { score, at, w, h };
  }
  for (const [b, x, y] of best.at) b.move(x, y);
  return { w: best.w, h: best.h };
}

// ---- one connected part, with every group that a line enters laid open

function compound(part, own, home, X) {
  const { S } = X, leaves = [], groups = [], leafOf = new Map(), ends = new Set(own.flatMap(e => [e.from, e.to]));
  const holds = (b, id) => b.id == id || (b.children || []).some(c => holds(c, id));
  const add = (b, path) => { const n = { b, path, i: leaves.length, up: [], down: [], du: S.down ? b.height : b.width, dv: S.down ? b.width : b.height, dc: S.down ? b.core || b.width : b.height }; leaves.push(n); leafOf.set(b.id, n); return n; };
  (function open(list, path) {
    for (const b of list) {
      if (!b.children || ![...ends].some(id => id != b.id && holds(b, id))) { close(b, X); add(b, path); continue; }
      const p = { top: 0, left: 0, bottom: 0, right: 0, ...b.pad }, min = b.min || [0, 0], g = { b, up: path.at(-1), depth: path.length, i: groups.length, ps: S.down ? p.top : p.left, pe: S.down ? p.bottom : p.right, qs: S.down ? p.left : p.top, qe: S.down ? p.right : p.bottom, mu: min[S.down ? 1 : 0], mv: min[S.down ? 0 : 1], leaves: [], start: { edge: 1 }, end: { edge: -1 } };
      groups.push(g); const at = [...path, g];
      // What no line from outside reaches, directly or through a neighbour, is packed into one block.
      const kid = new Map(); for (const c of b.children) (function mark(k) { kid.set(k.id, c); for (const j of k.children || []) mark(j); })(c);
      const near = new Map(b.children.map(c => [c, []])), seen = new Set();
      for (const e of X.edges) { const x = kid.get(e.from), y = kid.get(e.to); if (x && y && x != y) { near.get(x).push(y); near.get(y).push(x); } else if (x && !y && e.to != b.id) seen.add(x); else if (y && !x && e.from != b.id) seen.add(y); }
      for (const c of seen) for (const d of near.get(c)) seen.add(d);
      for (const e of X.edges) if (kid.has(e.from) && kid.has(e.to) && kid.get(e.from) != kid.get(e.to) && seen.has(kid.get(e.from)) && !own.includes(e)) { own.push(e); ends.add(e.from).add(e.to); }
      const rest = b.children.filter(c => !seen.has(c)); open(b.children.filter(c => seen.has(c)), at);
      if (rest.length) { const inner = { id: b.id + '\u0000rest', children: rest }, r = arrange(inner, X); inner.width = r.w; inner.height = r.h; const n = add(inner, at); n.rest = b; }
    }
  })(part, []);
  for (const n of leaves) for (const g of n.path) g.leaves.push(n);
  // A line to an open group is planned to one box in it and cut where it meets the border.
  const lines = [];
  for (const e of own) {
    const end = (id, out) => { const n = leafOf.get(id); if (n) return [n, null]; const g = groups.find(g => g.b.id == id); return g ? [out ? g.leaves.at(-1) : g.leaves[0], g] : [null, null]; };
    const [a, ga] = end(e.from, true), [b, gb] = end(e.to, false);
    if (a && b && a != b && !ga?.leaves.includes(b) && !gb?.leaves.includes(a)) lines.push({ e, a, b, ga, gb, i: lines.length }); else e.points = [];
  }
  let best = null;
  const n = leaves.length, sorts = S.mode == 'tree' ? [{ tree: true }] : n <= 40 ? [{}, { late: true }, { flip: true }, { late: true, flip: true }] : n <= 100 ? [{}, { flip: true }] : [{}];
  const tries = groups.length ? [...sorts.map(t => ({ ...t, apart: true })), sorts[0]] : sorts;
  // Every arrangement is ordered; only the promising ones are worked out in full.
  const most = n <= 24 ? 4 : 2; let list = tries;
  if (tries.length > most) { for (const t of tries) t.guess = plan(leaves, groups, lines, S, t, true); list = [...tries].sort((a, b) => a.guess - b.guess).slice(0, most); }
  for (const t of list) { const r = plan(leaves, groups, lines, S, t); if (!best || r.score < best.score - .5) best = r; }
  const { place, w, h } = best; place(home);
  // The packed blocks give their boxes back to the group.
  for (const n of leaves) if (n.rest) for (const c of n.b.children) { c.x += n.b.x; c.y += n.b.y; }
  for (const e of X.edges) if (e.home?.id.endsWith?.('\u0000rest') && leaves.some(n => n.b == e.home)) { for (const p of [...e.points, ...(e.labelAt ? [e.labelAt] : [])]) { p.x += e.home.x; p.y += e.home.y; } e.home = home; }
  // Children of open groups count from their group, like all others.
  const top = [...groups].reverse(); for (const g of top) for (const c of g.b.children) { c.x -= g.b.x; c.y -= g.b.y; }
  return { w, h, move(dx, dy) { for (const c of part) { c.x += dx; c.y += dy; } for (const { e } of lines) for (const p of [...e.points, ...(e.labelAt ? [e.labelAt] : [])]) { p.x += dx; p.y += dy; } } };
}

// Rows closer than EVEN are one row. TIE is what straight lines between neighbours are worth against longer ones, POISE what
// balance is worth and SIZE how much a small drawing counts.
const EVEN = .005, TIE = 1.6, POISE = 6, SIZE = .8;
// How large a drawing is, for one with this shape of page.
const bulk = (U, V, S) => { const [w, h] = S.down ? [V, U] : [U, V]; return (w * h + Math.max(w / S.aspect, h) ** 2 * S.aspect) / (S.node * S.node) * SIZE; };
// `u` runs along the flow and `v` across it.
function plan(leaves, groups, lines, S, t, guess) {
  const { late, flip, tree, apart } = t;
  // 1. Turn round the lines that close a cycle. With `apart`, groups that feed one another
  // are put one after the other, so a line may also be turned because its groups were.
  const walk = (all, next) => { const state = new Map(), order = [], back = new Set(), into = new Set(all.flatMap(n => next(n).map(x => x[0]))); const visit = n => { state.set(n, 1); for (const [m, key] of next(n)) { if (state.get(m) == 1) back.add(key); else if (!state.has(m)) visit(m); } state.set(n, 2); order.unshift(n); }; for (const n of [...all.filter(n => !into.has(n)), ...all]) if (!state.has(n)) visit(n); return { order, back }; };
  const arcs = [];
  if (apart) {
    const level = new Map();
    for (const l of lines) { let i = 0; while (l.a.path[i] && l.a.path[i] == l.b.path[i]) i++; const x = l.a.path[i] || l.a, y = l.b.path[i] || l.b, home = l.a.path[i - 1] || 0, L = level.get(home) || level.set(home, new Map()).get(home); if (!L.has(x)) L.set(x, new Map()); if (!L.has(y)) L.set(y, new Map()); if (!L.get(x).has(y)) L.get(x).set(y, []); L.get(x).get(y).push(l); }
    for (const L of level.values()) {
      const all = [...L.keys()].sort((a, b) => (a.leaves ? a.leaves[0].i : a.i) - (b.leaves ? b.leaves[0].i : b.i)), { back } = walk(all, x => [...L.get(x)]);
      for (const x of all) for (const [y, list] of L.get(x)) { const turned = back.has(list), [p, q] = turned ? [y, x] : [x, y]; for (const l of list) l.back = turned; if (p.leaves || q.leaves) arcs.push([p.leaves ? p.end : p, q.leaves ? q.start : q, 1]); }
    }
  } else { const out = new Map(leaves.map(n => [n, []])); for (const l of lines) out.get(l.a).push([l.b, l]); const { back } = walk(leaves, n => out.get(n)); for (const l of lines) l.back = back.has(l); }
  // In a tree each box hangs from the first that reaches it; its other lines do not move it.
  const hung = new Set(), all = [...leaves];
  for (const l of lines) { const [a, b] = l.back ? [l.b, l.a] : [l.a, l.b]; l.s = a; l.t = b; l.light = tree && hung.has(b); hung.add(b); arcs.push([a, b, 1]); }
  if (apart) for (const g of groups) { all.push(g.start, g.end); arcs.push([g.start, g.end, 0]); for (const n of g.leaves) arcs.push([g.start, n, 0], [n, g.end, 0]); if (g.up) arcs.push([g.up.start, g.start, 0], [g.end, g.up.end, 0]); }

  // 2. Columns: as early as possible, then each box slides to where its lines are shortest.
  const ups = new Map(all.map(n => [n, []])), downs = new Map(all.map(n => [n, []])), ties = new Map(all.map(n => [n, 0]));
  for (const [a, b, d] of arcs) { downs.get(a).push([b, d]); ups.get(b).push([a, d]); } for (const l of lines) { ties.set(l.s, ties.get(l.s) + 1); ties.set(l.t, ties.get(l.t) - 1); }
  const { order } = walk(all, n => downs.get(n));
  for (const n of order) n.layer = 0;
  for (const n of order) for (const [m, d] of downs.get(n)) m.layer = Math.max(m.layer, n.layer + d);
  const low = n => Math.max(0, ...ups.get(n).map(([m, d]) => m.layer + d)), high = n => Math.min(...downs.get(n).map(([m, d]) => m.layer - d));
  if (late) for (const n of [...order].reverse()) if (downs.get(n).length) n.layer = high(n);
  for (let pass = 0, moved = true; moved && pass < 12; pass++) {
    moved = false;
    for (const n of pass % 2 ? order : [...order].reverse()) { const pull = n.edge ? n.edge : ties.get(n), h = high(n), to = pull > 0 && h < Infinity ? h : pull < 0 ? low(n) : n.layer; if (to != n.layer) { n.layer = to; moved = true; } }
  }
  const labels = lines.some(l => l.e.label), k = labels ? 2 : 1, first = Math.min(...leaves.map(n => n.layer));
  for (const n of leaves) { n.layer = (n.layer - first) * k; n.up = []; n.down = []; }
  const count = Math.max(...leaves.map(n => n.layer)) + 1, layers = Array.from({ length: count }, () => []);
  for (const n of leaves) layers[n.layer].push(n);

  // A line keeps a place in every column it passes, and one as large as its text in one of them.
  // It stays in the group it comes from until that ends, then goes straight to its target's.
  for (const g of groups) { const at = g.leaves.map(n => n.layer); g.from = Math.min(...at); g.to = Math.max(...at); }
  for (const l of lines) {
    const half = (l.s.layer + l.t.layer) / 2, route = y => { const a = l.s.path.filter(g => g.to >= y), b = l.t.path.filter(g => g.from <= y); return a.length > b.length || (a.length == b.length && y < half) ? a : b; };
    const mid = l.e.label ? Math.floor((l.s.layer + l.t.layer) / 2 / 2) * 2 + 1 : -1; let last = l.s; l.items = [l.s];
    for (let y = l.s.layer + 1; y < l.t.layer; y++) {
      const d = { line: l, path: route(y), du: 0, dv: 0, i: l.s.i + .5, up: [last], down: [], layer: y };
      if (y == mid) { d.label = true; d.du = S.down ? l.e.label.height : l.e.label.width; d.dv = S.down ? l.e.label.width : l.e.label.height; }
      last.down.push(d); layers[y].push(d); l.items.push(d); last = d;
    }
    last.down.push(l.t); l.t.up.push(last); l.items.push(l.t);
  }
  // A group fills its columns even where it has nothing, so that nobody else moves in.
  for (const g of groups) for (let y = g.from; y <= g.to; y++) if (!layers[y].some(n => n.path.includes(g))) { const path = []; for (let q = g; q; q = q.up) path.unshift(q); layers[y].push({ fill: true, path, du: 0, dv: 0, i: g.leaves[0].i, up: [], down: [], layer: y }); }

  layers.forEach(L => L.forEach((n, i) => { n.c = i; }));
  if (t.order) layers.forEach((L, y) => { const was = [...L]; t.order[y].forEach((c, i) => { L[i] = was[c]; }); });
  else { const c = rank(layers, groups, S, flip); t.order = layers.map(L => L.map(n => n.c)); if (guess) { let U = 0, V = 0; const wide = new Map();
    for (const g of [...groups].reverse()) { const inner = groups.filter(q => q.up == g); let m = g.mv; for (let y = g.from; y <= g.to; y++) { let v = g.qs + g.qe - S.node; for (const n of layers[y]) if (n.path.at(-1) == g) v += n.dv + (n.b ? S.node : S.edge); for (const q of inner) if (q.from <= y && y <= q.to) v += wide.get(q) + S.node; m = Math.max(m, v); } wide.set(g, m); }
    for (const [y, L] of layers.entries()) { U += Math.max(...L.map(n => n.du)) + S.layer / k; let v = -S.node; for (const n of L) if (!n.path.length) v += n.dv + (n.b ? S.node : S.edge); for (const g of groups) if (!g.up && g.from <= y && y <= g.to) v += wide.get(g) + S.node; V = Math.max(V, v); }
    return c * 16 + bulk(U, V, S); } }

  // Lines tied to a side that does not face the flow go round their box, in a place next to it.
  for (const l of lines) for (const end of ['s', 't']) {
    const n = l[end], tie = (end == 's') != l.back ? l.e.fromAt : l.e.toAt; l[end + 'Tie'] = null; if (!tie || ((end == 's') != l.back ? l.ga : l.gb)) continue;
    const side = (S.down ? { top: 'in', bottom: 'out', left: 'low', right: 'high' } : { left: 'in', right: 'out', top: 'low', bottom: 'high' })[tie.side]; if (!side) continue;
    const t = l[end + 'Tie'] = { side, at: Math.min(.95, Math.max(.05, tie.at ?? .5)) }; if (side == (end == 's' ? 'out' : 'in')) continue;
    const L = layers[n.layer], w = t.wrap = { line: l, wrap: n, path: n.path, du: 0, dv: 0, up: [], down: [], layer: n.layer, low: side == 'low' || (side != 'high' && l.i % 2 == 0) };
    L.splice(L.indexOf(n) + (w.low ? 0 : 1), 0, w);
    const o = end == 's' ? l.items[1] : l.items.at(-2), [p, q] = end == 's' ? ['down', 'up'] : ['up', 'down'];
    n[p].splice(n[p].indexOf(o), 1); w[p].push(o); o[q][o[q].indexOf(n)] = w; if (end == 's') l.items[0] = w; else l.items[l.items.length - 1] = w;
  }
  settle(layers, groups, S);
  return draw(leaves, groups, lines, layers, S);
}

// 3. Orders each column to cross few lines. Two groups keep the same order everywhere, and
// what makes no difference stays in the order it was written.
function rank(layers, groups, S, flip) {
  for (const L of layers) L.sort((a, b) => a.i - b.i);
  for (const g of groups) g.key = g.leaves[0].i;
  const sort = (L, key) => {
    const walk = (items, depth) => {
      const seen = new Map(), out = [];
      for (const n of items) { const g = n.path[depth]; if (!g) out.push({ key: key(n), items: [n] }); else if (seen.has(g)) seen.get(g).items.push(n); else { const o = { key: g.key, g, items: [n] }; seen.set(g, o); out.push(o); } }
      out.sort((a, b) => a.key - b.key); return out.flatMap(o => o.g ? walk(o.items, depth + 1) : o.items);
    };
    return walk(L, 0);
  };
  const place = L => { let at = 0; L.forEach((n, i) => { n.pos = i; at += i ? (n.dv + L[i - 1].dv) / 2 + (n.b && L[i - 1].b ? S.node : S.edge) : 0; n.v = at; }); for (const n of L) n.v -= at / 2; };
  // Crossings between two columns: for each line, how many of the earlier ones end further on.
  const widest = Math.max(...layers.map(L => L.length)) + 2, tree = new Int32Array(widest);
  const cross = A => {
    let c = 0, n = 0; tree.fill(0);
    for (const a of A) { const d = a.down; for (const m of d) { let less = 0; for (let k = m.pos + 1; k > 0; k -= k & -k) less += tree[k]; c += n - less; } for (const m of d) for (let k = m.pos + 1; k < widest; k += k & -k) tree[k]++; n += d.length; }
    return c;
  };
  const total = () => { let c = 0; for (let i = 0; i + 1 < layers.length; i++) c += cross(layers[i]); return c; };
  const between = (a, b, side) => { const p = a[side], q = b[side]; let c = 0; for (let i = 0; i < p.length; i++) { const x = p[i].pos; for (let j = 0; j < q.length; j++) if (x > q[j].pos) c++; } return c; };
  const swaps = (tidy) => { for (let turn = 0, moved = true; moved && turn < 8; turn++) { moved = false; for (const L of layers) for (let i = 0; i + 1 < L.length; i++) {
    const a = L[i], b = L[i + 1]; if (a.path.at(-1) != b.path.at(-1)) continue;
    const gain = between(a, b, 'up') + between(a, b, 'down') - between(b, a, 'up') - between(b, a, 'down');
    if (gain > 0 || (tidy && !gain && a.b && b.b && a.i > b.i)) { L[i] = b; L[i + 1] = a; b.pos = i; a.pos = i + 1; const v = a.v; a.v = b.v; b.v = v; moved = true; }
  } } };
  // Moves one box or line to the best place in its group, past single boxes and whole groups.
  const sift = () => { let moved = false; for (let y = 0; y < layers.length; y++) for (const n of [...layers[y]]) {
    const L = layers[y], d = n.path.length, home = n.path[d - 1], from = L.indexOf(n); let best = 0, to = from;
    for (const way of [-1, 1]) for (let i = from + way, sum = 0; L[i] && L[i].path[d - 1] == home;) {
      const g = L[i].path[d]; do { sum += way < 0 ? between(n, L[i], 'up') + between(n, L[i], 'down') - between(L[i], n, 'up') - between(L[i], n, 'down') : between(L[i], n, 'up') + between(L[i], n, 'down') - between(n, L[i], 'up') - between(n, L[i], 'down'); i += way; } while (g && L[i]?.path[d] == g);
      if (sum < best) { best = sum; to = i - way; }
    }
    if (to != from) { L.splice(from, 1); L.splice(to, 0, n); for (let i = Math.min(from, to); i <= Math.max(from, to); i++) L[i].pos = i; moved = true; }
  } return moved; };
  // Two groups change places in every column at once.
  const near = (y, y1) => { let c = 0; for (let i = Math.max(0, y - 1); i <= y1 && i + 1 < layers.length; i++) c += cross(layers[i]); return c; };
  const pairs = groups.flatMap((g, i) => groups.slice(i + 1).filter(h => h.up == g.up && h.from <= g.to && g.from <= h.to).map(h => [g, h]));
  // Whether groups with the same parent can still keep one order in all columns.
  const agree = home => {
    const d = home ? home.depth + 1 : 0, after = new Map(), state = new Map();
    for (const L of layers) { let last = null; for (const n of L) { const g = n.path[d]; if (!g || g == last || (d && n.path[d - 1] != home)) continue; if (last) (after.get(last) || after.set(last, new Set()).get(last)).add(g); last = g; } }
    const clean = g => { state.set(g, 1); for (const h of after.get(g) || []) if (state.get(h) == 1 || (!state.has(h) && !clean(h))) return false; state.set(g, 2); return true; };
    return [...after.keys()].every(g => state.has(g) || clean(g));
  };
  const trade = () => { let moved = false; for (const [g, h] of pairs) {
    const y0 = Math.max(g.from, h.from), y1 = Math.min(g.to, h.to), was = near(y0, y1), old = layers.slice(y0, y1 + 1);
    for (let y = y0; y <= y1; y++) { const L = layers[y], at = n => n.path.includes(g) ? 1 : n.path.includes(h) ? 2 : 0, a = L.filter(n => at(n) == 1), b = L.filter(n => at(n) == 2), first = at(L.find(at)), out = []; let ga = 0, gb = 0; for (const n of L) { const w = at(n); if (!w) out.push(n); else if (w == first) { if (!ga++) out.push(...(first == 1 ? b : a)); } else if (!gb++) out.push(...(first == 1 ? a : b)); } layers[y] = out; out.forEach((n, i) => { n.pos = i; }); }
    if (near(y0, y1) < was && agree(g.up)) moved = true; else old.forEach((L, i) => { layers[y0 + i] = L; L.forEach((n, k) => { n.pos = k; }); });
  } return moved; };
  const keep = () => layers.map(L => [...L]), load = s => s.forEach((L, i) => { layers[i] = [...L]; place(layers[i]); });
  const mean = a => a.reduce((s, m) => s + m.v, 0) / a.length; let least = Infinity, best = null, seed = 1; const chance = () => (seed = seed * 48271 % 2147483647) / 2147483647;
  const size = layers.reduce((s, L) => s + L.length, 0), starts = Math.max(1, Math.min(20, Math.round((size > 400 ? 2400 : 1200) / size)));
  const mixed = () => { let c = 0; for (const L of layers) for (let i = 0; i < L.length; i++) if (L[i].b) for (let j = i + 1; j < L.length; j++) if (L[j].b && L[i].i > L[j].i && L[i].path.at(-1) == L[j].path.at(-1)) c++; return c * .1; };
  // The written order comes first, and only fewer crossings can replace it.
  for (let start = 0; start < starts && least; start++) {
    if (start) { for (const g of groups) g.key = chance(); const by = new Map(); for (const L of layers) for (const n of L) by.set(n, chance()); for (let i = 0; i < layers.length; i++) { layers[i] = sort(layers[i], n => by.get(n)); place(layers[i]); } }
    else for (let i = 0; i < layers.length; i++) { layers[i] = sort(layers[i], n => n.i); place(layers[i]); }
    let low = total(), mine = keep();
    for (let sweep = 0, idle = 0; sweep < 20 && low && idle < 5; sweep++, idle++) {
      const fwd = (sweep % 2 == 0) != !!flip, side = fwd ? 'up' : 'down', other = fwd ? 'down' : 'up';
      for (const g of groups) { let s = 0, c = 0; for (const n of g.leaves) for (const w of ['up', 'down']) for (const m of n[w]) if (!m.path.includes(g)) { s += m.v; c++; } const own = mean(g.leaves); g.key = c ? s / c * .75 + own * .25 : own; }
      for (const i of fwd ? layers.keys() : [...layers.keys()].reverse()) { layers[i] = sort(layers[i], n => n[side].length ? mean(n[side]) : sweep > 5 && n[other].length ? mean(n[other]) : n.v); place(layers[i]); }
      swaps(); const c = total(); if (c < low) { low = c; mine = keep(); idle = 0; }
    }
    load(mine); for (let i = 0; i < 6 && low; i++) { const a = sift(), b = trade(); if (!a && !b) break; } low = total() + mixed(); if (low < least) { least = low; best = keep(); }
  }
  load(best); swaps(true); return least;
}

// 4. Rows: every box sits in the middle of its neighbours, as far as the others allow.
function settle(layers, groups, S) {
  const items = layers.flat(), vars = [...items], aside = S.down ? S.edgeNode * 1.1 : Math.max(S.edgeNode, S.node * .4), lead = new Map();
  for (const g of groups) { g.lo = { g, bound: -1, v: 0 }; g.hi = { g, bound: 1, v: 0 }; vars.push(g.lo, g.hi); }
  for (const n of vars) { n.before = []; n.after = []; }
  const tie = (a, b, gap) => { b.before.push([a, gap]); a.after.push([b, gap]); };
  const gap = (a, b) => a.wrap == b || b.wrap == a ? S.edgeNode : a.fill || b.fill ? 0 : a.b && b.b ? S.node : a.b || b.b ? (a.wrap || b.wrap || a.label || b.label ? S.edgeNode 
    // A name stands under its box: only a line that passes there needs the room.
    : !S.down && b.b ? S.edgeNode * 1.1 : aside) : a.label || b.label ? S.edge * .6 : S.edge;
  for (const L of layers) (function walk(list, depth, g) {
    let prev = null; const parts = [], seen = new Map();
    for (const n of list) { const q = n.path[depth]; if (!q) parts.push(n); else if (seen.has(q)) seen.get(q).push(n); else { const l = [n]; seen.set(q, l); parts.push({ q, l }); } }
    for (const p of parts) {
      const lo = p.q ? p.q.lo : p, hi = p.q ? p.q.hi : p, half = p.q ? 0 : p.dv / 2;
      if (!prev) { if (g) tie(g.lo, lo, g.qs + half); } else tie(prev.hi, lo, prev.half + half + (p.q || prev.q ? (p.q && prev.q) || p.b || prev.n?.b ? S.node * .75 : S.edgeNode : gap(prev.n, p)));
      prev = { hi, half, q: p.q, n: p }; if (p.q) walk(p.l, depth + 1, p.q);
    }
    if (prev && g) tie(prev.hi, g.hi, prev.half + g.qe);
  })(L, 0, null);
  for (const g of groups) tie(g.lo, g.hi, Math.max(g.mv, 1));
  const topo = [], mark = new Set(), go = (n, side) => { mark.add(n); for (const [m] of n[side]) if (!mark.has(m)) go(m, side); topo.push(n); };
  for (const n of vars) if (!mark.has(n)) go(n, 'before');
  topo.forEach((n, i) => { n.id = i; });

  // The pulls: long lines want to be straight most of all.
  const pulls = new Map(vars.map(n => [n, []]));
  for (const n of items) for (const m of n.down) { const w = (n.line && m.line ? 8 : n.line || m.line ? .4 : 1) * ((n.line || m.line)?.light ? .05 : 1); pulls.get(n).push([m, w]); pulls.get(m).push([n, w]); }
  const N = topo.length, want = new Float64Array(N), power = new Float64Array(N);
  const solve = () => { const a = project(topo, want, power, 'before', 1), b = project([...topo].reverse(), want, power, 'after', -1); topo.forEach((n, i) => { n.v = (a[i] + b[i]) / 2; }); };
  for (const n of topo) { want[n.id] = 0; power[n.id] = n.g ? .01 : 1; } solve();
  const rounds = N > 500 ? 10 : N > 200 ? 16 : 24;
  for (let r = 0; r < rounds; r++) {
    for (const n of topo) {
      if (n.g) { const l = n.bound < 0 ? n.after : n.before, e = l.map(([m, d]) => m.v + n.bound * d); want[n.id] = n.bound < 0 ? Math.min(...e) : Math.max(...e); power[n.id] = .01; continue; }
      let s = 0, w = 0; for (const [m, p] of pulls.get(n)) { s += m.v * p; w += p; }
      if (n.wrap) { s += (n.wrap.v + (n.low ? -1 : 1) * (n.wrap.dv / 2 + S.edgeNode)) * 2; w += 2; }
      if (n.fill) { const g = n.path.at(-1); s = (g.lo.v + g.hi.v) / 2 * .01; w = .01; }
      want[n.id] = w ? n.v + (s / w - n.v) * .8 : n.v; power[n.id] = w || .01;
    }
    solve();
  }
  straighten(items, topo, S);
  for (const g of [...groups].reverse()) { const lo = Math.min(...g.lo.after.filter(x => x[0] != g.hi).map(([m, d]) => m.v - d)), hi = Math.max(...g.hi.before.filter(x => x[0] != g.lo).map(([m, d]) => m.v + d)), short = Math.max(0, g.mv - (hi - lo)); const a = Math.max(g.lo.v, Math.min(lo - short / 2, g.hi.v - g.mv)); g.v0 = a; g.v1 = Math.max(hi, a + g.mv); g.lo.v = g.v0; g.hi.v = g.v1; }
}

// Nearest positions to the wanted ones that keep all distances: boxes that touch move as one
// block, at the balance point of what they want. `way` -1 does the same from the far side.
function project(order, want, power, side, way) {
  const N = order.length, owner = new Array(N), off = new Float64Array(N), at = new Float64Array(N);
  for (const n of order) {
    const i = n.id; let b = { list: [n], w: power[i], s: power[i] * want[i] * way, at: want[i] * way }; owner[i] = b; off[i] = 0;
    for (;;) {
      let worst = 1e-7, hit = null;
      for (const m of b.list) { const x = b.at + off[m.id]; for (const [l, d] of m[side]) { const o = owner[l.id]; if (o == b || !o) continue; const v = o.at + off[l.id] + d - x; if (v > worst) { worst = v; hit = [l, m, d]; } } }
      if (!hit) break;
      const [l, m, d] = hit, o = owner[l.id], by = off[l.id] + d - off[m.id];
      if (o.list.length >= b.list.length) { for (const q of b.list) { off[q.id] += by; owner[q.id] = o; o.list.push(q); } o.s += b.s - b.w * by; o.w += b.w; b = o; }
      else { for (const q of o.list) { off[q.id] -= by; owner[q.id] = b; b.list.push(q); } b.s += o.s + o.w * by; b.w += o.w; }
      b.at = b.s / b.w;
    }
  }
  for (const n of order) { let x = owner[n.id].at + off[n.id]; for (const [l, d] of n[side]) x = Math.max(x, at[l.id] + d); at[n.id] = x; }
  if (way < 0) for (let i = 0; i < N; i++) at[i] = -at[i];
  return at;
}

// Removes the small steps that are left, and shares rows between columns, but never at the
// price of balance: a box with several lines on one side stays in their middle.
function straighten(items, topo, S) {
  const real = items.filter(n => !n.fill), joints = [];
  // How far two boxes may be out of line and still have straight lines: less with every line more.
  const play = (n, side) => Math.min(n.dc * .3, Math.max(0, n.dc * .72 - (n[side].length - 1) * S.edge) / 2 + .5);
  for (const n of real) n.joints = [];
  for (const n of real) for (const m of n.down) { const soft = n.line || m.line, slack = n.line && m.line ? EVEN : Math.min(n.line ? Infinity : play(n, 'down'), m.line ? Infinity : play(m, 'up')), j = { n, m, slack, soft: !!soft, weight: (n.line || m.line)?.light ? .05 : soft ? 1 : TIE }; joints.push(j); n.joints.push(j); m.joints.push(j); }
  const price = j => { const d = Math.abs(j.n.v - j.m.v); return (d / S.node * .6 + (d > j.slack ? 1 : d > EVEN ? j.soft ? .12 : .35 : 0)) * j.weight; };
  const poise = n => { let c = 0; if (n.line) return 0; for (const side of ['up', 'down']) { const l = n[side].filter(m => m.b); if (l.length > 1) { let s = 0; for (const m of l) s += m.v; c += Math.min(2.4, Math.abs(s / l.length - n.v) / S.node * POISE); } } return c; };
  const boxes = real.filter(n => n.b), level = n => n.b && boxes.some(m => m.layer != n.layer && Math.abs(m.v - n.v) < EVEN) ? 0 : n.b ? .2 : 0;
  const shift = (block, by) => {
    const moved = new Map(), queue = [], way = by > 0 ? 'after' : 'before', sign = Math.sign(by); for (const n of block) { moved.set(n, n.v); n.v += by; queue.push(n); }
    for (let i = 0; i < queue.length && queue.length < 4000; i++) { const n = queue[i]; for (const [m, d] of n[way]) { const short = (n.v - m.v) * sign + d; if (short > 1e-6) { if (!moved.has(m)) moved.set(m, m.v); m.v += short * sign; queue.push(m); } } }
    return moved;
  };
  const passes = topo.length > 400 ? 2 : topo.length > 150 ? 3 : 8, most = topo.length > 400 ? 3 : topo.length > 150 ? 5 : 8;
  for (let pass = 0, better = true; better && pass < passes; pass++) {
    better = false;
    for (const alone of [false, true]) { const seen = new Set(); for (const start of real) {
      if (alone ? start.line : seen.has(start)) continue;
      const block = new Set([start]); if (!alone) { for (const n of block) for (const j of n.joints) if (Math.abs(j.n.v - j.m.v) <= EVEN) { block.add(j.n); block.add(j.m); } for (const n of block) seen.add(n); }
      const wants = new Set(), note = x => { if (Math.abs(x) > EVEN) wants.add(x); };
      for (const n of block) { for (const j of n.joints) { const m = j.n == n ? j.m : j.n; if (!block.has(m)) note(m.v - n.v); } if (n.b) for (const side of ['up', 'down']) { const l = n[side].filter(m => m.b); if (l.length > 1) note(l.reduce((s, m) => s + m.v, 0) / l.length - n.v); } }
      if (start.b) for (const m of boxes) if (m.layer != start.layer && Math.abs(m.v - start.v) < S.node * .5) note(m.v - start.v);
      let best = 0, gain = .02;
      for (const by of [...wants].sort((a, b) => Math.abs(a) - Math.abs(b)).slice(0, most)) {
        const moved = shift(block, by), js = new Set(), ns = new Set(); for (const n of moved.keys()) if (n.joints) { ns.add(n); for (const j of n.joints) { js.add(j); ns.add(j.n); ns.add(j.m); } }
        const sum = () => { let c = 0; for (const j of js) c += price(j); for (const n of ns) c += poise(n) + level(n); return c; };
        const after = sum(); for (const [n, v] of moved) n.v = v; const won = sum() - after; if (won > gain) { gain = won; best = by; }
      }
      if (best) { shift(block, best); better = true; }
    } }
  }
}

// 5. Lines: a place on the side of each box, then a track of their own between the columns.
function draw(leaves, groups, lines, layers, S) {
  const E = S.edge, at = new Map(), spot = (l, n, end) => n.line && !n.b ? n.v : at.get(l)[end];
  for (const l of lines) at.set(l, {});
  const sides = new Map(), side = (n, w) => { const key = w + n.i; if (!sides.has(key)) sides.set(key, { n, list: [] }); return sides.get(key).list; };
  for (const l of lines) { const a = l.items[0], b = l.items.at(-1); if (a.b) side(a, 's').push({ l, end: 's', to: l.items[1] }); if (b.b) side(b, 't').push({ l, end: 't', to: l.items.at(-2) }); }
  const tied = (n, tie) => n.v + (tie.at - .5) * n.dc, wraps = new Map();
  for (const l of lines) for (const end of ['s', 't']) { const w = l[end + 'Tie']?.wrap; if (!w) continue; const { side: at, wrap } = { side: l[end + 'Tie'].side, wrap: w.wrap }; if (!wraps.has(wrap)) wraps.set(wrap, []); wraps.get(wrap).push(w); if (at == 'in' || at == 'out') side(wrap, at == 'out' ? 's' : 't').push({ l, to: w, ghost: true, fixed: tied(wrap, l[end + 'Tie']) }); }
  for (const list of wraps.values()) { list.sort((a, b) => Math.abs(a.v - a.wrap.v) - Math.abs(b.v - b.wrap.v)); list.forEach((w, i) => { w.far = S.edgeNode * (.85 - .6 * (list.length - 1 - i) / list.length); }); }
  for (const { n, list } of sides.values()) {
    for (const p of list) { const tie = !p.ghost && p.l[p.end + 'Tie']; if (tie) p.fixed = tied(n, tie); p.key = p.fixed ?? p.to.v; }
    list.sort((p, q) => p.key - q.key || p.l.i - q.l.i); const half = n.dc * (list.length > 7 ? .48 : list.length > 4 ? .44 : .36), step = Math.min(E, list.length > 1 ? half * 2 / (list.length - 1) : 0);
    list.forEach((p, i) => { p.lo = n.v - half + i * step; p.hi = n.v + half - (list.length - 1 - i) * step; p.list = list; p.i = i; p.step = step; p.n = n; if (!p.ghost) at.get(p.l)[p.end + 'Port'] = p; if (p.fixed != null) p.v = p.fixed; });
  }
  // Beside ends with a fixed place, the others take the free places that are left.
  for (const { n, list } of sides.values()) { const fixed = list.filter(p => p.fixed != null), rest = list.filter(p => p.fixed == null); if (!fixed.length || !rest.length) continue; const m = list.length * 2, g = n.dc * .92 / m, free = Array.from({ length: m + 1 }, (_, i) => n.v + (i - m / 2) * g).filter(v => fixed.every(p => Math.abs(p.v - v) > g * .7)); let from = 0; rest.forEach((p, i) => { const want = Math.min(n.v + n.dc * .3, Math.max(n.v - n.dc * .3, p.key)), last = free.length - rest.length + i; let k = from; for (let j = from; j <= last; j++) if (Math.abs(free[j] - want) < Math.abs(free[k] - want)) k = j; p.v = free[k] ?? n.v; from = k + 1; }); }
  // Ends that can face each other do, the shortest first; the others share the space evenly.
  const range = p => { let lo = p.lo, hi = p.hi; for (const q of p.list) if (q.v != null && q != p) { if (q.i < p.i) lo = Math.max(lo, q.v + (p.i - q.i) * p.step); else hi = Math.min(hi, q.v - (q.i - p.i) * p.step); } return p.v != null ? [p.v, p.v] : [lo, hi]; };
  const even = p => p.n.v + (p.i - (p.list.length - 1) / 2) * p.step;
  const pairs = lines.flatMap(l => { const p = at.get(l).sPort, q = at.get(l).tPort, one = l.items.length == 2; return one ? p && q ? [[p, q]] : p ? [[p, null, l.items[1].v]] : q ? [[q, null, l.items[0].v]] : [] : [...(p ? [[p, null, l.items[1].v]] : []), ...(q ? [[q, null, l.items.at(-2).v]] : [])]; });
  const wish = ([p, q, v]) => q ? (even(p) + even(q)) / 2 : v, far = ([p, q, v]) => Math.abs(even(p) - (q ? even(q) : v));
  for (const pair of pairs.sort((a, b) => far(a) - far(b))) { const [p, q, v] = pair, [a, b] = range(p), [c, d] = q ? range(q) : [v, v], lo = Math.max(a, c), hi = Math.min(b, d); if (lo > hi + .01) continue; const x = Math.min(hi, Math.max(lo, wish(pair))); p.v = x; if (q) q.v = x; }
  for (const { list } of sides.values()) for (const p of list) if (p.v == null) { const [lo, hi] = range(p); p.v = Math.min(p.n.v + p.n.dc * .48, Math.max(p.n.v - p.n.dc * .48, Math.min(Math.max(lo, hi), Math.max(lo, even(p))))); }
  for (const o of at.values()) { o.s = o.sPort?.v; o.t = o.tPort?.v; }

  // The gaps between two columns: room for the borders of groups, and a track per line that turns.
  const n = layers.length, open = Array(n).fill(0), shut = Array(n).fill(0), thick = layers.map(L => Math.max(0, ...L.map(x => x.du)));
  const inner = (g, key, y) => g[key] + Math.max(0, ...groups.filter(q => q.up == g && (key == 'ps' ? q.from == y : q.to == y)).map(q => inner(q, key, y)));
  for (const g of groups) if (!g.up) { open[g.from] = Math.max(open[g.from], inner(g, 'ps', g.from)); shut[g.to] = Math.max(shut[g.to], inner(g, 'pe', g.to)); }
  for (const g of groups) if (g.up && g.up.from != g.from) open[g.from] = Math.max(open[g.from], inner(g, 'ps', g.from)); for (const g of groups) if (g.up && g.up.to != g.to) shut[g.to] = Math.max(shut[g.to], inner(g, 'pe', g.to));
  const start = [open[0]], turns = [];
  for (let y = 0; y + 1 < n; y++) {
    const list = [];
    for (const l of lines) { const i = y - l.items[0].layer; if (i < 0 || i + 1 >= l.items.length) continue; const p = l.items[i], q = l.items[i + 1], a = p.b ? at.get(l).s : p.v, b = q.b ? at.get(l).t : q.v; if (Math.abs(a - b) > .01) list.push({ l, i, a, b, lo: Math.min(a, b), hi: Math.max(a, b) }); }
    const used = tracks(list, E), wraps = layers[y].some(x => x.wrap) || layers[y + 1].some(x => x.wrap) ? S.edgeNode : 0, half = n > 1 && layers[y].concat(layers[y + 1]).every(x => !x.b) || lines.some(l => l.e.label) ? .5 : 1;
    const room = Math.max(S.layer * half, S.edgeNode * 2 + (used - 1) * E) + wraps, borders = shut[y] + open[y + 1];
    const from = start[y] + thick[y] + shut[y]; for (const t of list) { const u = k => from + room / 2 + (k - (used - 1) / 2) * E; t.u = u(t.track); if (t.second != null) t.u2 = u(t.second); }
    start.push(start[y] + thick[y] + room + borders); turns.push(list);
  }
  // A group too short for its name gets the room after its last column.
  const edge = g => { const inside = groups.filter(q => q.up == g); g.u0 = Math.min(start[g.from], ...inside.map(q => (edge(q), q.u0))) - g.ps; g.u1 = Math.max(start[g.to] + thick[g.to], ...inside.map(q => q.u1)) + g.pe; };
  for (const g of groups) if (!g.up) edge(g);
  for (const g of [...groups].reverse()) { const more = g.mu - (g.u1 - g.u0); if (more <= 0) continue; const from = g.u1 - g.pe; for (let y = g.to + 1; y < n; y++) start[y] += more; for (const L of turns.slice(g.to)) for (const t of L) { t.u += more; if (t.u2 != null) t.u2 += more; } for (const q of groups) { if (q.u0 >= from) q.u0 += more; if (q == g || q.u1 > from + g.pe || (q.to > g.to)) q.u1 += more; } }

  const mid = x => start[x.layer] + thick[x.layer] / 2, paths = new Map();
  for (const l of lines) {
    const pts = [], port = (x, end, wrap) => {
      const tie = l[end + 'Tie'], b = wrap ? wrap.wrap : x, c = mid(b), out = end == 's' ? 1 : -1;
      if (!wrap) return [[c + out * b.du / 2, at.get(l)[end]]];
      const v = b.v + (wrap.low ? -1 : 1) * b.dc / 2;
      if (tie.side == 'low' || tie.side == 'high') { const u = c + (tie.at - .5) * b.du; return [[u, v], [u, wrap.v]]; }
      const u = c - out * b.du / 2, w = b.v + (tie.at - .5) * b.dc; return [[u, w], [u - out * wrap.far, w], [u - out * wrap.far, wrap.v]];
    };
    const a = l.items[0], b = l.items.at(-1); pts.push(...port(a, 's', a.wrap ? a : null));
    l.items.slice(0, -1).forEach((_, i) => { const t = turns[a.layer + i].find(t => t.l == l); if (!t) return; if (t.second != null) pts.push([t.u, t.a], [t.u, t.m], [t.u2, t.m], [t.u2, t.b]); else pts.push([t.u, t.a], [t.u, t.b]); });
    pts.push(...port(b, 't', b.wrap ? b : null).reverse());
    paths.set(l, unbend(pts));
  }
  // The drawing starts where its first box, group or line does.
  const vs = [...leaves.flatMap(x => [x.v - x.dv / 2, x.v + x.dv / 2]), ...groups.flatMap(g => [g.v0, g.v1]), ...[...paths.values()].flat().map(p => p[1])], us = [0, start[n - 1] + thick[n - 1] + shut[n - 1], ...groups.map(g => g.u1), ...[...paths.values()].flat().map(p => p[0])];
  const u0 = Math.min(...us), v0 = Math.min(...vs), U = Math.max(...us) - u0, V = Math.max(...vs) - v0;
  const spots = new Map(leaves.map(x => [x, [mid(x) - x.du / 2 - u0, x.v - x.dv / 2 - v0]])), frames = groups.map(g => [g, g.u0 - u0, g.v0 - v0, g.u1 - g.u0, g.v1 - g.v0]), texts = new Map();
  for (const l of lines) { const d = l.items.find(x => x.label); if (d) texts.set(l, [mid(d) - u0, d.v - v0]); for (const p of paths.get(l)) { p[0] -= u0; p[1] -= v0; } }
  const back = new Map(lines.map(l => [l, l.back])), xy = ([u, v]) => S.down ? { x: v, y: u } : { x: u, y: v }, w = S.down ? V : U, h = S.down ? U : V;
  const put = () => { for (const [x, p] of spots) Object.assign(x.b, xy(p)); for (const [g, a, b, c, d] of frames) Object.assign(g.b, xy([a, b]), S.down ? { width: d, height: c } : { width: c, height: d }); };
  // Few crossings first, then few turns, short lines, a small drawing and balance.
  let score = bulk(U, V, S); const runs = [];
  for (const [l, p] of paths) { score += (p.length - 2) * 3; for (let i = 1; i < p.length; i++) { score += (Math.abs(p[i][0] - p[i - 1][0]) + Math.abs(p[i][1] - p[i - 1][1])) / S.node; runs.push([l, p[i - 1], p[i]]); } }
  const on = (x, a, b) => x > Math.min(a, b) + .01 && x < Math.max(a, b) - .01, flat = runs.filter(r => r[1][1] == r[2][1]), tall = runs.filter(r => r[1][1] != r[2][1]);
  for (const [l, a, b] of flat) for (const [m, c, d] of tall) if (l != m && on(c[0], a[0], b[0]) && on(a[1], c[1], d[1])) score += 16;
  for (const x of leaves) for (const s of [x.up.filter(m => m.b), x.down.filter(m => m.b)]) if (s.length > 1) score += Math.min(3, Math.abs(s.reduce((t, m) => t + m.v, 0) / s.length - x.v) / S.node * 3);
  if (S.penalty) { put(); score += S.penalty({ width: w, height: h }, new Map(leaves.flatMap(x => x.rest ? [] : [[x.b.id, x.b]]))); }
  return { score, w, h, place(home) {
    put();
    for (const [l, p] of paths) {
      let pts = p.map(xy); if (back.get(l)) pts.reverse();
      if (l.ga) pts = cut(pts, l.ga.b, true); if (l.gb) pts = cut(pts, l.gb.b, false);
      l.e.points = pts; l.e.home = home; if (texts.has(l)) l.e.labelAt = xy(texts.get(l));
    }
  } };
}

// Gives each turning line a track, so that lines cross little and never share a stretch.
function tracks(list, E) {
  if (!list.length) return 1;
  const near = E * .6, meet = (p, q) => p.lo < q.hi + near && q.lo < p.hi + near, inside = (x, p) => x > p.lo + .01 && x < p.hi - .01;
  // What it costs that p turns before q.
  const cost = (p, q) => (inside(p.b, q) ? 1 : 0) + (inside(q.a, p) ? 1 : 0) + (Math.abs(p.b - q.a) < near ? 100 : 0);
  const order = []; for (const p of [...list].sort((p, q) => (p.b > p.a ? -p.a : p.a) - (q.b > q.a ? -q.a : q.a))) {
    let sum = 0; for (const q of order) if (meet(p, q)) sum += cost(p, q); let best = sum, at = 0;
    order.forEach((q, i) => { if (meet(p, q)) sum += cost(q, p) - cost(p, q); if (sum < best) { best = sum; at = i + 1; } }); order.splice(at, 0, p);
  }
  let used = 0; order.forEach((p, i) => { p.track = 0; for (let j = 0; j < i; j++) if (meet(order[j], p)) p.track = Math.max(p.track, order[j].track + 1); used = Math.max(used, p.track + 1); });
  // Two lines that swap places cannot both turn once: one takes two steps around the other.
  order.forEach((p, i) => { for (const q of order.slice(i + 1)) if (meet(p, q) && p.track < q.track && Math.abs(p.b - q.a) < near && p.second == null) { const taken = list.flatMap(t => [t.a, t.b]); let m = null, room = 0; for (let k = 1; k < 12; k++) { const x = p.a + (p.b - p.a) * k / 12, r = Math.min(...taken.map(y => Math.abs(y - x))); if (r > room) { room = r; m = x; } } p.second = used++; p.m = m; } });
  return used;
}

// ---- lines that are not planned: loops, a group to its own box, and the free modes

function simple(e, X) {
  const { S, box } = X, a = box.get(e.from), b = box.get(e.to), r = S.edgeNode;
  if (a == b) { const x = a.x + a.width, y = a.y; e.points = [{ x, y: y + a.height * .3 }, { x: x + r, y: y + a.height * .3 }, { x: x + r, y: y - r }, { x: x - a.width * .3, y: y - r }, { x: x - a.width * .3, y }]; if (e.label) e.labelAt = { x: x + r, y: y - r / 2 }; return; }
  const holds = (g, c) => X.chain(c).includes(g), out = holds(a, b), g = out ? a : holds(b, a) ? b : null;
  if (!g) { e.points = link(a, b, X); if (e.label) e.labelAt = half(e.points); return; }
  // From a group to something in it: straight in from the nearest border with a clear way.
  const c = g == a ? b : a, cx = c.x + c.width / 2, cy = c.y + c.height / 2, ways = [[{ x: g.x, y: cy }, { x: c.x, y: cy }], [{ x: g.x + g.width, y: cy }, { x: c.x + c.width, y: cy }], [{ x: cx, y: g.y }, { x: cx, y: c.y }], [{ x: cx, y: g.y + g.height }, { x: cx, y: c.y + c.height }]];
  const cost = ([p, q]) => Math.abs(p.x - q.x) + Math.abs(p.y - q.y) + [...box.values()].filter(k => k != c && !k.children && hits(p, q, k, 2)).length * 1e4;
  const best = ways.reduce((p, q) => cost(q) < cost(p) ? q : p); e.points = g == a ? best : best.reverse(); if (e.label) e.labelAt = half(e.points);
}
const half = p => { const m = Math.floor((p.length - 1) / 2); return { x: (p[m].x + p[m + 1].x) / 2, y: (p[m].y + p[m + 1].y) / 2 }; };
// Whether a straight line passes through a box.
function hits(p, q, b, by) {
  let lo = 0, hi = 1; for (const [a, d, x0, x1] of [[p.x, q.x - p.x, b.x - by, b.x + b.width + by], [p.y, q.y - p.y, b.y - by, b.y + b.height + by]]) { if (Math.abs(d) < 1e-9) { if (a <= x0 || a >= x1) return false; continue; } const s = (x0 - a) / d, t = (x1 - a) / d; lo = Math.max(lo, Math.min(s, t)); hi = Math.min(hi, Math.max(s, t)); } return hi > lo + 1e-6;
}
// A straight line between two boxes, bent round the ones in between.
function link(a, b, X, depth = 0) {
  const c = k => ({ x: k.x + k.width / 2, y: k.y + k.height / 2 }), rim = (k, to) => { const m = c(k), dx = to.x - m.x, dy = to.y - m.y, w = (k.core || k.width) / 2, t = Math.min(dx ? w / Math.abs(dx) : Infinity, dy ? k.height / 2 / Math.abs(dy) : Infinity, 1); return { x: m.x + dx * t, y: m.y + dy * t }; };
  const skip = new Set([...X.chain(a), ...X.chain(b)]), walls = [...X.box.values()].filter(k => !k.children && !skip.has(k)), by = X.S.edgeNode;
  const round = (p, q, n) => { if (n > 5) return []; const w = walls.filter(k => hits(p, q, k, 3)).sort((k, m) => Math.hypot(c(k).x - p.x, c(k).y - p.y) - Math.hypot(c(m).x - p.x, c(m).y - p.y))[0]; if (!w) return []; const corners = [[-1, -1], [1, -1], [1, 1], [-1, 1]].map(([i, j]) => ({ x: c(w).x + i * (w.width / 2 + by), y: c(w).y + j * (w.height / 2 + by) })).filter(m => !walls.some(k => m.x > k.x && m.x < k.x + k.width && m.y > k.y && m.y < k.y + k.height)); if (!corners.length) return []; const len = m => Math.hypot(m.x - p.x, m.y - p.y) + Math.hypot(m.x - q.x, m.y - q.y) + walls.filter(k => hits(p, m, k, 3) || hits(m, q, k, 3)).length * 200, m = corners.reduce((x, y) => len(y) < len(x) ? y : x); return [...round(p, m, n + 1), m, ...round(m, q, n + 1)]; };
  const via = round(c(a), c(b), 0); return [rim(a, via[0] || c(b)), ...via, rim(b, via.at(-1) || c(a))];
}
// Keeps the part of a line outside a group.
function cut(p, g, start) {
  const q = start ? [...p].reverse() : [...p], inside = k => k.x > g.x + .01 && k.x < g.x + g.width - .01 && k.y > g.y + .01 && k.y < g.y + g.height - .01, i = q.findIndex(inside); if (i < 1) return p;
  const a = q[i - 1], b = q[i], x = near0(a.x, b.x) ? a.x : a.x <= g.x + .01 ? g.x : g.x + g.width, y = near0(a.y, b.y) ? a.y : a.y <= g.y + .01 ? g.y : g.y + g.height, r = [...q.slice(0, i), { x, y }]; return start ? r.reverse() : r;
}
const near0 = (a, b) => Math.abs(a - b) < .01;
function unbend(p) { const q = p.filter((a, i) => !i || !near0(a[0], p[i - 1][0]) || !near0(a[1], p[i - 1][1])); return q.filter((a, i) => !i || i == q.length - 1 || !((near0(q[i - 1][0], a[0]) && near0(a[0], q[i + 1][0])) || (near0(q[i - 1][1], a[1]) && near0(a[1], q[i + 1][1])))); }
// Rounds every corner as far as the lines around it allow.
function curve(p) {
  if (p.length < 3) return p; const out = [p[0]], mid = (a, b) => ({ x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 });
  for (let i = 1; i + 1 < p.length; i++) { const a = i == 1 ? p[0] : mid(p[i - 1], p[i]), b = i + 2 == p.length ? p[i + 1] : mid(p[i], p[i + 1]); for (let k = i == 1 ? 1 : 0; k <= 10; k++) { const t = k / 10, s = 1 - t; out.push({ x: s * s * a.x + 2 * s * t * p[i].x + t * t * b.x, y: s * s * a.y + 2 * s * t * p[i].y + t * t * b.y }); } }
  return out.filter((q, i) => !i || Math.hypot(q.x - out[i - 1].x, q.y - out[i - 1].y) > .01);
}

// ---- the free modes: rings around the busiest box, or distances like the number of steps

function spread(home, X) {
  const { S } = X, list = home.children || []; for (const c of list) if (c.children) { const p = { top: 0, left: 0, bottom: 0, right: 0, ...c.pad }, min = c.min || [0, 0], r = spread(c, X); c.width = Math.max(r.w + p.left + p.right, min[0]); c.height = Math.max(r.h + p.top + p.bottom, min[1]); for (const k of c.children) { k.x += p.left + (c.width - r.w - p.left - p.right) / 2; k.y += p.top + (c.height - r.h - p.top - p.bottom) / 2; } }
  const inside = new Map(); for (const c of list) (function mark(b) { inside.set(b.id, c); for (const k of b.children || []) mark(k); })(c);
  const near = new Map(list.map(c => [c, new Set()])); for (const e of X.edges) { const a = inside.get(e.from), b = inside.get(e.to); if (a && b && a != b) { near.get(a).add(b); near.get(b).add(a); } }
  const seen = new Set(), blocks = [], single = [];
  for (const c of list) { if (seen.has(c)) continue; const part = [c]; seen.add(c); for (const n of part) for (const m of near.get(n)) if (!seen.has(m)) { seen.add(m); part.push(m); } if (part.length == 1) single.push(c); else blocks.push((S.mode == 'radial' ? rings : force)(part.sort((a, b) => list.indexOf(a) - list.indexOf(b)), near, S)); }
  if (single.length) blocks.push(grid(single, S)); return pack(blocks, S);
}
function steps(from, near) { const d = new Map([[from, 0]]), q = [from]; for (const n of q) for (const m of near.get(n)) if (!d.has(m)) { d.set(m, d.get(n) + 1); q.push(m); } return d; }
function finishBlock(list) { const x = Math.min(...list.map(c => c.x)), y = Math.min(...list.map(c => c.y)); for (const c of list) { c.x -= x; c.y -= y; } return { w: Math.max(...list.map(c => c.x + c.width)), h: Math.max(...list.map(c => c.y + c.height)), move(dx, dy) { for (const c of list) { c.x += dx; c.y += dy; } } }; }
function rings(list, near, S) {
  const far = c => Math.max(...steps(c, near).values()), hub = list.reduce((a, b) => { const d = far(b) - far(a) || near.get(a).size - near.get(b).size; return d < 0 ? b : a; });
  const depth = steps(hub, near), kids = new Map(list.map(c => [c, []])), seen = new Set([hub]), q = [hub]; for (const n of q) for (const m of [...near.get(n)].sort((a, b) => list.indexOf(a) - list.indexOf(b))) if (!seen.has(m)) { seen.add(m); kids.get(n).push(m); q.push(m); }
  const size = c => Math.hypot(c.width, c.height), weight = c => kids.get(c).length ? Math.max(size(c), kids.get(c).reduce((s, k) => s + weight(k), 0)) : size(c) + S.node * .5, turn = new Map([[hub, 0]]);
  (function fan(n, from, to) { const total = kids.get(n).reduce((s, k) => s + weight(k), 0); let a = from; for (const k of kids.get(n)) { const b = a + (to - from) * weight(k) / total; turn.set(k, (a + b) / 2); fan(k, a, b); a = b; } })(hub, -Math.PI / 2 - Math.PI / Math.max(1, kids.get(hub).length), Math.PI * 1.5 - Math.PI / Math.max(1, kids.get(hub).length));
  const last = Math.max(...depth.values()), R = [0]; for (let d = 1; d <= last; d++) { const ring = list.filter(c => depth.get(c) == d).sort((a, b) => turn.get(a) - turn.get(b)); let r = R[d - 1] + Math.max(...list.filter(c => depth.get(c) == d - 1).map(size)) / 2 + Math.max(...ring.map(size)) / 2 + S.layer * .8; if (ring.length > 1) ring.forEach((c, i) => { const n = ring[(i + 1) % ring.length], a = (turn.get(n) - turn.get(c) + Math.PI * 4) % (Math.PI * 2); if (a > .001 && a < Math.PI) r = Math.max(r, (size(c) / 2 + size(n) / 2 + S.node * .3) / 2 / Math.sin(a / 2)); }); R.push(r); }
  for (const c of list) { const r = R[depth.get(c)], a = turn.get(c); c.x = Math.cos(a) * r - c.width / 2; c.y = Math.sin(a) * r - c.height / 2; } return finishBlock(list);
}
function force(list, near, S) {
  const n = list.length, D = list.map(c => { const s = steps(c, near); return list.map(m => s.get(m)); }), size = list.map(c => Math.hypot(c.width, c.height)), unit = S.layer + size.reduce((a, b) => a + b) / n;
  const P = list.map((c, i) => [Math.cos(i * 2.399963) * unit * Math.sqrt(i + .5), Math.sin(i * 2.399963) * unit * Math.sqrt(i + .5)]);
  for (let r = 0; r < 120; r++) for (let i = 0; i < n; i++) { let x = 0, y = 0, w = 0; for (let j = 0; j < n; j++) { if (i == j) continue; const l = D[i][j] * unit, k = 1 / (l * l), dx = P[i][0] - P[j][0], dy = P[i][1] - P[j][1], d = Math.hypot(dx, dy) || 1; x += k * (P[j][0] + dx / d * l); y += k * (P[j][1] + dy / d * l); w += k; } P[i] = [x / w, y / w]; }
  // Turned so that it is wide, then boxes that touch are pushed apart.
  let xx = 0, xy = 0, yy = 0; const mx = P.reduce((s, p) => s + p[0], 0) / n, my = P.reduce((s, p) => s + p[1], 0) / n; for (const [x, y] of P) { xx += (x - mx) ** 2; xy += (x - mx) * (y - my); yy += (y - my) ** 2; } const a = -Math.atan2(2 * xy, xx - yy) / 2, cos = Math.cos(a), sin = Math.sin(a);
  list.forEach((c, i) => { const x = P[i][0] - mx, y = P[i][1] - my; c.x = x * cos - y * sin - c.width / 2; c.y = x * sin + y * cos - c.height / 2; });
  const gap = S.node * .55; for (let r = 0, moved = true; moved && r < 200; r++) { moved = false; for (let i = 0; i < n; i++) for (let j = i + 1; j < n; j++) { const p = list[i], q = list[j], dx = p.x + p.width / 2 - q.x - q.width / 2, dy = p.y + p.height / 2 - q.y - q.height / 2, ox = (p.width + q.width) / 2 + gap - Math.abs(dx), oy = (p.height + q.height) / 2 + gap - Math.abs(dy); if (ox <= .01 || oy <= .01) continue; moved = true; if (ox < oy) { const s = (dx < 0 ? -1 : 1) * ox / 2; p.x += s; q.x -= s; } else { const s = (dy < 0 ? -1 : 1) * oy / 2; p.y += s; q.y -= s; } } }
  return finishBlock(list);
}

// Moves everything so that boxes and lines start at the origin.
function fit(graph, box) {
  const xs = [0, graph.width], ys = [0, graph.height], points = graph.edges.flatMap(e => [...e.points, ...(e.labelAt ? [e.labelAt] : [])]);
  for (const p of points) { xs.push(p.x); ys.push(p.y); }
  const x0 = Math.min(...xs), y0 = Math.min(...ys); graph.width = Math.max(...xs) - x0; graph.height = Math.max(...ys) - y0;
  for (const b of box.values()) if (b != graph) { b.x -= x0; b.y -= y0; } for (const p of new Set(points)) { p.x -= x0; p.y -= y0; }
}
