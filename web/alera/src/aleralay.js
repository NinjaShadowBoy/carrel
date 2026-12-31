// AleraLay: layered layout of nested boxes with right-angled connectors, written
// from the general Sugiyama method: break cycles, give every box a layer, order the
// layers to cross less, straighten, then route each line around the boxes.
//
// graph: { down, node, layer, edgeNode, edge, part, aspect, children, edges }. The five
// distances are between boxes, between layers, from line to box, between lines, and
// between unconnected parts. A box is { id, width, height, core }, where core
// is how wide its visible part is if narrower, a group { id, children,
// pad: { top, left, bottom, right }, min: [width, height] }, an edge { from, to }.
// penalty(graph, boxes), if given, adds to the score of an arrangement; lower is better.
// The answer has the width and height to expect, and finish(), which does the long part:
// every box gets x, y, width and height, every edge gets points, all from the top left.
export function aleralay(graph) {
  const S = graph;
  const parent = new Map(), box = new Map();
  (function index(b) { box.set(b.id, b); for (const c of b.children || []) { parent.set(c.id, b.id); index(c); } })(graph);
  const chain = id => { const a = [id]; while (parent.has(a[0])) a.unshift(parent.get(a[0])); return a; };
  // Each line is arranged inside the smallest group that holds both of its ends.
  // Boxes that it leaves on the way there are tied to something outside their group.
  const links = new Map(), tied = new Set(), ends = [];
  for (const e of graph.edges || []) {
    const a = chain(e.from), b = chain(e.to);
    let i = 0; while (i < a.length && a[i] == b[i]) i++;
    if (i == a.length || i == b.length) continue;
    (links.get(a[i - 1]) || links.set(a[i - 1], []).get(a[i - 1])).push([a[i], b[i], e.from, e.to]);
    for (const id of [...a.slice(i + 1), ...b.slice(i + 1)]) tied.add(id);
    ends.push([a, b, i], [b, a, i]);
  }
  // A group is first arranged blind. Later passes know where the other end of each
  // line that enters it ended up, and order the boxes to match. Levels take turns,
  // or both would swap at once and cross again. The best pass wins.
  let hints = new Map(), best = null;
  const tried = new Set(), good = [], done = new Map();
  const attempt = (hints, moves) => {
    const known = { hints, tied, moves, done, options: [] };
    size(graph, S, links, known, box, parent);
    (function absolute(b, x, y) { b.x = x; b.y = y; for (const c of b.children || []) absolute(c, x + c.x, y + c.y); })(graph, 0, 0);
    const boxes = [graph, ...box.values()].map(b => [b, b.x, b.y, b.width, b.height]);
    const key = boxes.map(([, x, y]) => `${Math.round(x)},${Math.round(y)}`).join(' ');
    if (tried.has(key)) return null;
    tried.add(key);
    // Leaving the usual layer must be worth it: rows of equals look tidier.
    const untidy = moves.filter(m => m[1] == '+' || m[1] == '-').length * 5;
    const found = { score: judge(graph, box, S) + untidy, untidy, boxes, hints, moves, options: known.options };
    good.push(found); good.sort((a, b) => a.score - b.score); good.length = Math.min(good.length, FINAL);
    return found;
  };
  for (let pass = 0; pass < 7; pass++) {
    const found = attempt(hints, []);
    if (found && (!best || found.score < best.score)) best = found;
    const far = new Map();
    for (const [a, b, i] of ends) {
      const f = box.get(b.at(-1)), at = S.down ? f.x + f.width / 2 : f.y + f.height / 2;
      for (let j = i; j < a.length; j++) {
        if (j == i && a.length == i + 1 && b.length == i + 1) continue;
        if ((j + pass) % 2) continue;
        (far.get(a[j]) || far.set(a[j], []).get(a[j])).push(at);
      }
    }
    if (!ends.some(([a, , i]) => a.length > i + 1)) break;
    hints = new Map([...hints, ...[...far].map(([id, l]) => [id, l.reduce((x, y) => x + y) / l.length])]);
  }
  // Then boxes trade places, one pair at a time, for as long as that helps.
  for (let budget = Math.min(600, 8000 / box.size), better = true; better && budget > 0;) {
    better = false;
    for (const move of best.options) {
      if (budget-- <= 0) break;
      const found = attempt(best.hints, [...best.moves, move]);
      if (found && found.score < best.score - .01) { best = found; better = true; break; }
    }
  }
  return { width: good[0].boxes[0][3], height: good[0].boxes[0][4], finish: () => drawBest(graph, box, S, good) };
}

function drawBest(graph, box, S, good) {
  // The best few are drawn quickly, and the winner of those with care.
  const put = g => { for (const [b, x, y, width, height] of g.boxes) Object.assign(b, { x, y, width, height }); return graph; };
  const few = good.slice(0, graph.edges.length > 40 ? 1 : graph.edges.length > 24 ? 4 : FINAL);
  if (few.length > 1) {
    for (const g of few) { route(put(g), box, S, true); g.drawn = judge(graph, box, S, true) + g.untidy; }
    few.sort((a, b) => a.drawn - b.drawn);
  }
  // Those that are close are all drawn with care: the quick drawing cannot tell them apart.
  const order = graph.edges.length, last = few.filter((g, i) => i < (order > 24 ? 2 : 3) && g.drawn < few[0].drawn + 32), finals = last.length > 1 ? last : few.slice(0, 1);
  let kept = null;
  for (const g of finals) {
    route(put(g), box, S);
    const score = finals.length > 1 ? judge(graph, box, S, true) + g.untidy : 0;
    if (!kept || score < kept.score) kept = { score, boxes: [graph, ...box.values()].map(b => [b, b.x, b.y, b.width, b.height]), lines: graph.edges.map(e => e.points) };
  }
  put(kept); graph.edges.forEach((e, i) => { e.points = kept.lines[i]; });
  return graph;
}
const FINAL = 7;

// Lower is better: few crossings first, then few turns, short lines and a small drawing.
// Until the lines are routed, straight ones between the boxes stand in for them.
function judge(graph, box, S, routed) {
  const mid = id => { const b = box.get(id); return { x: b.x + b.width / 2, y: b.y + b.height / 2 }; };
  const runs = [];
  let bends = 0, length = 0, crossings = 0, blocked = 0;
  graph.edges.forEach((e, i) => {
    const pts = routed ? e.points : [mid(e.from), mid(e.to)];
    bends += pts.length - 2;
    for (let k = 1; k < pts.length; k++) { length += Math.abs(pts[k - 1].x - pts[k].x) + Math.abs(pts[k - 1].y - pts[k].y); runs.push([i, pts[k - 1], pts[k]]); }
  });
  const turn = (a, b, c) => (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
  for (let n = 0; n < runs.length; n++) {
    const [i, a, b] = runs[n];
    for (let m = n + 1; m < runs.length; m++) {
      const [j, c, d] = runs[m];
      if (i != j && turn(a, b, c) * turn(a, b, d) < 0 && turn(c, d, a) * turn(c, d, b) < 0) crossings++;
    }
  }
  // A box in the way of a straight line means a detour later.
  if (!routed) for (const b of box.values()) {
    if (b.children) continue;
    const c = { x: b.x + b.width / 2, y: b.y + b.height / 2 }, reach = Math.min(b.width, b.height) / 2;
    for (const [, p, q] of runs) {
      const dx = q.x - p.x, dy = q.y - p.y, l = dx * dx + dy * dy; if (!l) continue;
      const t = ((c.x - p.x) * dx + (c.y - p.y) * dy) / l;
      if (t > .02 && t < .98 && (p.x + t * dx - c.x) ** 2 + (p.y + t * dy - c.y) ** 2 < reach * reach) blocked++;
    }
  }
  return crossings * (routed ? 16 : 12) + blocked * 4 + bends * (routed ? 3 : 1) + length / S.node + graph.width * graph.height / (S.node * S.node * 8) + (S.penalty?.(graph, box) || 0);
}

// Sizes a group from its content, deepest first; children end up relative to it.
function size(b, S, links, known, box, parent) {
  for (const c of b.children || []) if (c.children) size(c, S, links, known, box, parent);
  // How far from the middle of a child its line really ends, across the flow.
  const off = (child, id) => {
    if (child == id) return 0;
    const [at, wide] = S.down ? ['x', 'width'] : ['y', 'height'];
    let sum = box.get(id)[wide] / 2;
    for (let k = id; k != child; k = parent.get(k)) sum += box.get(k)[at];
    return sum - box.get(child)[wide] / 2;
  };
  // Lines reach a box anywhere on the middle part of its side.
  const reach = id => { const e = box.get(id); return (S.down ? e.core || e.width : e.height) * .3; };
  const own = (links.get(b.id) || []).map(([x, y, from, to]) => [x, y, off(x, from), off(y, to), reach(from), reach(to)]);
  const p = { top: 0, left: 0, bottom: 0, right: 0, ...b.pad }, min = b.min || [0, 0];
  const list = b.children || [], moves = known.moves.filter(m => m[2] == b.id);
  // Most tries change one group only: the others are taken from the last time.
  const key = JSON.stringify([b.id, moves, list.map(c => [c.width, c.height, known.hints.get(c.id)]), own.map(l => l.slice(2).map(Math.round))]);
  let inner = known.done.get(key);
  if (inner) list.forEach((c, i) => { [c.x, c.y] = inner.at[i]; });
  else {
    const options = [];
    inner = { ...arrange(list, own, S, { ...known, moves, options }), at: list.map(c => [c.x, c.y]), options: options.map(m => [...m, b.id]) };
    known.done.set(key, inner);
  }
  known.options.push(...inner.options);
  const named = p.bottom > p.top * 3;
  if (named && (b.children || []).some(c => c.x + p.left < min[0] && c.y + c.height > inner.h - S.edgeNode)) p.bottom += S.edgeNode * 1.7;
  b.width = Math.max(inner.w + p.left + p.right, min[0]);
  b.height = Math.max(inner.h + p.top + p.bottom, min[1]);
  const dx = p.left + (b.width - inner.w - p.left - p.right) / 2, dy = p.top + (b.height - inner.h - p.top - p.bottom) / 2;
  for (const c of b.children || []) { c.x += dx; c.y += dy; }
}

// Arranges sibling boxes. `u` runs along the flow and `v` across it.
function arrange(children, links, S, { hints, tied, moves, options }) {
  const nodes = children.map((c, i) => ({ c, i, du: S.down ? c.height : c.width, dv: S.down ? c.width : c.height, out: [], hint: hints.get(c.id) }));
  const byId = new Map(nodes.map(n => [n.c.id, n])), root = nodes.map((_, i) => i);
  const find = i => (root[i] == i ? i : (root[i] = find(root[i])));
  const edges = links.map(([a, b]) => [byId.get(a), byId.get(b)]).filter(([a, b]) => a && b && a != b);
  for (const [a, b] of edges) { a.out.push(b); root[find(a.i)] = find(b.i); }
  for (const n of nodes) n.off = new Map();
  for (const [a, b, x, y, h, k] of links) { const p = byId.get(a), q = byId.get(b); if (p && q && p != q && !p.off.has(q)) { p.off.set(q, { at: x, reach: h }); q.off.set(p, { at: y, reach: k }); } }
  const parts = new Map();
  for (const n of nodes) (parts.get(find(n.i)) || parts.set(find(n.i), []).get(find(n.i))).push(n);
  const where = part => { const l = part.filter(n => n.hint != null); return l.length ? l.reduce((s, n) => s + n.hint, 0) / l.length : Infinity; };
  const laid = [...parts.values()].sort((a, b) => where(a) - where(b) || 0).map(part => component(part, S, moves, options));
  trade(laid, p => p.nodes[0].c.id + '/', moves, options);
  // Unconnected parts are stacked across the flow, in as many shelves as keep the shape wanted.
  const area = laid.reduce((s, p) => s + (p.u + S.part) * (p.v + S.part), 0);
  // Parts with lines to the outside are kept side by side much longer, to stay next to what they talk to.
  const limit = Math.max(...laid.map(p => p.v), Math.sqrt(area * (S.down ? S.aspect : 1 / S.aspect)) * (children.some(c => tied.has(c.id)) ? 3 : 1.15), 0);
  let u = 0, v = 0, depth = 0, width = 0;
  for (const p of laid) {
    if (v && v + p.v > limit) { u += depth + S.part; v = 0; depth = 0; }
    for (const n of p.nodes) { n.c.x = S.down ? n.v + v : n.u + u; n.c.y = S.down ? n.u + u : n.v + v; }
    v += p.v + S.part; depth = Math.max(depth, p.u); width = Math.max(width, v - S.part);
  }
  const along = laid.length ? u + depth : 0;
  return S.down ? { w: width, h: along } : { w: along, h: width };
}

// Applies the trades asked for to one row, and lists those that could be tried next.
function trade(row, name, moves, options) {
  for (const [a, b] of moves) {
    const i = row.findIndex(n => name(n) == a), j = row.findIndex(n => name(n) == b);
    if (i >= 0 && j >= 0) [row[i], row[j]] = [row[j], row[i]];
  }
  for (let i = 0; i + 1 < row.length; i++) options.push([name(row[i]), name(row[i + 1])]);
  for (let i = 0; i + 2 < row.length; i++) options.push([name(row[i]), name(row[i + 2])]);
}

// Lines boxes up with a neighbour, so that the line between them needs no turn. Boxes
// already in line move together, and push aside what is in their way.
function align(layers, gap, S) {
  const all = layers.flat(), none = { at: 0, reach: 0 };
  layers.forEach(L => L.forEach((n, i) => { n.pos = i; n.joints = []; n.row = L; }));
  for (const n of all) for (const m of n.down) {
    const a = n.dummy ? n.ends[0] : n, b = m.dummy ? m.ends[1] : m;
    const x = n.dummy ? none : a.off.get(b) || none, y = m.dummy ? none : b.off.get(a) || none;
    const j = { n, m, off: y.at - x.at, slack: n.dummy || m.dummy ? x.reach + y.reach : Math.min(x.reach, y.reach), soft: n.dummy || m.dummy };
    n.joints.push(j); m.joints.push(j);
  }
  const lean = j => j.m.mid + j.off - j.n.mid;
  const price = j => { const d = Math.abs(lean(j)); return (j.soft ? Math.max(0, d - j.slack) : d) / S.node + (d > j.slack + .5 ? STEP : !j.soft && d > .5 ? STEP / 3 : 0); };
  // Moves a block and whatever it bumps into; the answer is what was moved, and by how much.
  const shift = (block, by) => {
    const moved = new Map(), queue = [...block], way = Math.sign(by);
    for (const n of block) { moved.set(n, by); n.mid += by; }
    for (const n of queue) {
      const next = n.row[n.pos + way]; if (!next) continue;
      const short = (way > 0 ? gap(n, next) : gap(next, n)) - (next.mid - n.mid) * way;
      if (short > 1e-6) { moved.set(next, (moved.get(next) || 0) + short * way); next.mid += short * way; queue.push(next); }
    }
    return moved;
  };
  const back = moved => { for (const [n, by] of moved) n.mid -= by; };
  // Large drawings get fewer tries: this runs again for every arrangement.
  const large = all.length > 30;
  for (let pass = 0, better = true; better && pass < (large ? 2 : 10); pass++) {
    better = false;
    for (const alone of [false, true]) { const seen = new Set(); for (const start of all) {
      // Boxes in line are tried once, together; the places kept for a line only move with others.
      if (alone ? start.dummy : seen.has(start)) continue;
      const block = new Set([start]);
      if (!alone) for (const n of block) for (const j of n.joints) if (Math.abs(lean(j)) <= .5) { block.add(j.n); block.add(j.m); }
      if (!alone) for (const n of block) seen.add(n);
      const wants = new Set();
      for (const n of block) for (const j of n.joints) if (block.has(j.n) != block.has(j.m)) wants.add(Math.round((block.has(j.m) ? -lean(j) : lean(j)) * 100) / 100);
      let best = 0, gain = .01;
      for (const by of large ? [...wants].sort((a, b) => Math.abs(a) - Math.abs(b)).slice(0, 4) : wants) {
        if (Math.abs(by) < .02) continue;
        const moved = shift(block, by), touched = new Set([...moved.keys()].flatMap(n => n.joints)), sum = () => { let t = 0; for (const j of touched) t += price(j); return t; };
        const after = sum(); back(moved);
        const won = sum() - after; if (won > gain) { gain = won; best = by; }
      }
      if (best) { shift(block, best); better = true; }
    } }
  }
}
const STEP = 1.2; // what a line that is not straight costs, in box distances

function component(nodes, S, moves, options) {
  // 1. Turn round the lines that close a cycle.
  const state = new Map(), order = [], down = new Map(nodes.map(n => [n, []]));
  const visit = n => {
    state.set(n, 1);
    for (const m of n.out) {
      if (state.get(m) == 1) { down.get(m).push(n); continue; }
      if (!state.has(m)) visit(m);
      down.get(n).push(m);
    }
    state.set(n, 2); order.unshift(n);
  };
  const fed = new Set(nodes.flatMap(n => n.out));
  for (const n of [...nodes.filter(n => !fed.has(n)), ...nodes]) if (!state.has(n)) visit(n);
  const up = new Map(nodes.map(n => [n, []]));
  for (const n of nodes) for (const m of down.get(n)) up.get(m).push(n);

  // 2. Layers: as early as possible, then slide each box towards where most of its lines go.
  for (const n of order) n.layer = up.get(n).reduce((l, m) => Math.max(l, m.layer + 1), 0);
  for (let pass = 0, moved = true; moved && pass < 8; pass++) {
    moved = false;
    for (const n of [...order].reverse()) {
      const outs = down.get(n).length, ins = up.get(n).length;
      if (!outs || outs < ins) continue;
      const to = Math.min(...down.get(n).map(m => m.layer)) - 1;
      if ((outs > ins || !ins) && to > n.layer) { n.layer = to; moved = true; }
    }
  }
  // A box may be asked to sit one layer earlier or later, where its lines leave it room.
  for (const n of order) {
    const low = Math.max(-1, ...up.get(n).map(m => m.layer)) + 1, high = Math.min(...down.get(n).map(m => m.layer - 1), Math.max(...nodes.map(m => m.layer)));
    for (const [a, b] of moves) if (a == n.c.id && (b == '+' || b == '-')) n.layer = Math.max(low, Math.min(high, n.layer + (b == '+' ? 1 : -1)));
    if (n.layer < high) options.push([n.c.id, '+']); if (n.layer > low) options.push([n.c.id, '-']);
  }
  const first = Math.min(...nodes.map(n => n.layer));
  const layers = [], add = n => (layers[n.layer] ||= []).push(n);
  for (const n of order) { n.layer -= first; n.up = []; n.down = []; add(n); }
  // A line that skips layers gets a place in each, so the boxes there leave it room.
  for (const a of order) for (const b of down.get(a)) {
    let last = a;
    for (let l = a.layer + 1; l < b.layer; l++) {
      const d = { id: `${a.c.id}>${b.c.id}@${l}`, dummy: true, du: 0, dv: 0, layer: l, up: [last], down: [], ends: [a, b] };
      last.down.push(d); add(d); last = d;
    }
    last.down.push(b); b.up.push(last);
  }

  // 3. Order each layer to cross as few lines as possible, outside neighbours included.
  for (const L of layers) {
    const hinted = L.filter(n => n.hint != null).sort((a, b) => a.hint - b.hint);
    L.forEach((n, i) => { if (n.hint != null) L[i] = hinted.shift(); });
  }
  const outside = (a, b) => (a.hint != null && b.hint != null && a.hint > b.hint + 1 ? 1 : 0);
  const index = () => { for (const L of layers) L.forEach((n, i) => { n.pos = i; }); };
  const between = (a, b, side) => { let c = 0; for (const x of a[side]) for (const y of b[side]) if (x.pos > y.pos) c++; return c; };
  const crossings = () => {
    let c = 0;
    for (const L of layers) for (let i = 0; i < L.length; i++) for (let j = i + 1; j < L.length; j++) c += between(L[i], L[j], 'down') + outside(L[i], L[j]);
    return c;
  };
  index();
  let best = layers.map(L => [...L]), least = crossings();
  for (let sweep = 0, idle = 0; sweep < 24 && least && idle < 6; sweep++) {
    const fwd = sweep % 2 == 0, side = fwd ? 'up' : 'down';
    for (const L of fwd ? layers : [...layers].reverse()) {
      for (const n of L) n.key = n[side].length ? n[side].reduce((s, m) => s + m.pos, 0) / n[side].length : n.pos;
      L.sort((a, b) => a.key - b.key || a.pos - b.pos); L.forEach((n, i) => { n.pos = i; });
    }
    for (const L of layers) for (let i = 0; i + 1 < L.length; i++) {
      const [a, b] = [L[i], L[i + 1]];
      if (between(a, b, 'up') + between(a, b, 'down') + outside(a, b) > between(b, a, 'up') + between(b, a, 'down') + outside(b, a)) {
        L[i] = b; L[i + 1] = a; b.pos = i; a.pos = i + 1;
      }
    }
    const c = crossings();
    idle++;
    if (c < least) { idle = 0; least = c; best = layers.map(L => [...L]); }
  }
  best.forEach((L, i) => { layers[i] = L; trade(L, n => n.id || n.c.id, moves, options); }); index();

  // 4. Across the flow: pull every box to the middle of its neighbours without overlapping.
  // Two boxes with a line between them stay as far apart as two boxes side by side.
  const aside = Math.max(S.edgeNode, S.node / 2);
  const gap = (a, b) => (a.dv + b.dv) / 2 + (a.dummy && b.dummy ? S.edge : a.dummy || b.dummy ? aside : S.node);
  for (const L of layers) { let at = 0; L.forEach((n, i) => { at += i ? gap(L[i - 1], n) : 0; n.mid = at; }); for (const n of L) n.mid -= at / 2; }
  const median = a => { const s = a.map(m => m.mid).sort((x, y) => x - y), h = s.length >> 1; return s.length % 2 ? s[h] : (s[h - 1] + s[h]) / 2; };
  const settle = (L, sides) => {
    // Least-squares positions that keep the order and the gaps (pool adjacent violators).
    let shift = 0; const blocks = [];
    L.forEach((n, i) => {
      shift += i ? gap(L[i - 1], n) : 0;
      const near = sides.flatMap(s => n[s]);
      let weight = near.length ? (n.dummy ? 4 : 1) : 1e-3, sum = weight * ((near.length ? median(near) : n.mid) - shift), count = 1;
      while (blocks.length && blocks.at(-1).sum / blocks.at(-1).weight >= sum / weight) { const p = blocks.pop(); sum += p.sum; weight += p.weight; count += p.count; }
      blocks.push({ sum, weight, count });
    });
    let i = 0; shift = 0;
    for (const b of blocks) for (let k = 0; k < b.count; k++, i++) { shift += i ? gap(L[i - 1], L[i]) : 0; L[i].mid = b.sum / b.weight + shift; }
  };
  for (let pass = 0; pass < 8; pass++) {
    for (const L of layers) settle(L, ['up']);
    for (const L of [...layers].reverse()) settle(L, ['down']);
  }
  for (const L of layers) settle(L, ['up', 'down']);
  align(layers, gap, S);

  // 5. Along the flow: one band per layer, wider where many lines must turn.
  let u = 0;
  layers.forEach((L, i) => {
    const thick = Math.max(...L.map(n => n.du));
    for (const n of L) n.u = u + (thick - n.du) / 2;
    // Lines that turn side by side need a track each, where they overlap.
    const turns = L.flatMap(n => n.down.filter(m => Math.abs(m.mid - n.mid) > 1).map(m => [Math.min(m.mid, n.mid), Math.max(m.mid, n.mid)]));
    const tracks = Math.max(0, ...turns.map(([at]) => turns.filter(([a, b]) => a <= at && at < b).length));
    u += thick + (i + 1 < layers.length ? S.layer + Math.max(0, tracks - 3) * S.edge : 0);
  });
  const min = Math.min(...nodes.map(n => n.mid - n.dv / 2));
  for (const n of nodes) n.v = n.mid - n.dv / 2 - min;
  return { nodes, u, v: Math.max(...nodes.map(n => n.v + n.dv)) };
}

// Lines are found one at a time on a fine grid: short, few turns, around the boxes,
// and dearer where another line already runs.
const DIRS = [[1, 0], [0, 1], [-1, 0], [0, -1]];
const TURN = 36, CROSS = 50, STRICT = 110, ALONG = 160, SHARED = 200, BESIDE = 6, OUTSIDE = 1.5;

function route(graph, box, S, quick) {
  // Large drawings use a coarser grid, which is four times quicker to search.
  const cell = graph.width * graph.height > (quick ? 4000 : 30000) * (S.edge / 2) ** 2 ? S.edge : S.edge / 2;
  // Lines one fine cell apart are too close; one coarse cell apart is the distance wanted.
  const near = cell < S.edge ? BESIDE : 0;
  const clear = Math.max(1, Math.round(S.edgeNode * .9 / cell)), margin = clear * 4;
  const W = Math.ceil(graph.width / cell) + 2 * margin + 1, H = Math.ceil(graph.height / cell) + 2 * margin + 1, N = W * H;
  const gx = x => Math.round(x / cell) + margin, px = i => (i - margin) * cell;
  const inside = [gx(0), gx(graph.width), gx(graph.height)];
  const solid = new Uint8Array(N), rim = [new Uint8Array(N), new Uint8Array(N)], used = [new Uint8Array(N), new Uint8Array(N)];
  const fill = (grid, x0, y0, x1, y1, v) => { for (let y = Math.max(0, y0); y <= Math.min(H - 1, y1); y++) for (let x = Math.max(0, x0); x <= Math.min(W - 1, x1); x++) grid[y * W + x] = v; };
  for (const b of box.values()) {
    if (b == graph) continue;
    const x0 = gx(b.x), x1 = gx(b.x + b.width), y0 = gx(b.y), y1 = gx(b.y + b.height);
    if (!b.children) { fill(solid, x0 - clear + 1, y0 - clear + 1, x1 + clear - 1, y1 + clear - 1, 1); continue; }
    // A line may cross the border of a group but should not run along it, or over its name.
    for (const y of [y0, y1]) fill(rim[0], x0, y - 2, x1, y + 2, 4);
    for (const x of [x0, x1]) fill(rim[1], x - 2, y0, x + 2, y1, 4);
    const name = b.pad?.bottom || 0;
    for (const g of rim) fill(g, x0, gx(b.y + b.height - name * .7), x1, y1, 4);
  }

  // Where a line can leave a box: any grid line across a side, the middle being cheapest.
  const ports = (b, out, leaving) => {
    const found = [];
    DIRS.forEach(([dx, dy], dir) => {
      const along = dx ? b.height : b.core || b.width, at = dx ? b.y : b.x + (b.width - along) / 2, inset = Math.min(along * .18, S.edge);
      const mid = at + along / 2, flow = S.down ? 1 : 0, wanted = leaving ? flow : (flow + 2) % 4;
      // In the scene, the model hides a line at the back of its box and the label one at the front.
      const side = dir == wanted ? 0 : ((dir + 2) % 4 == wanted ? 24 : 16) + (dir == 3 ? 6 : dir == 1 && !S.down ? 12 : 0);
      const first = Math.ceil((at + inset) / cell), last = Math.floor((at + along - inset) / cell), middle = Math.round(mid / cell);
      for (let i = first; i <= last; i++) {
        const t = i * cell, edge = dx ? (dx > 0 ? b.x + b.width : b.x) : (dy > 0 ? b.y + b.height : b.y);
        const x = dx ? gx(edge) + dx * clear : i + margin, y = dx ? i + margin : gx(edge) + dy * clear;
        if (x < 0 || y < 0 || x >= W || y >= H) continue;
        // The stretch next to the box is outside the search: pay here for sharing it.
        const axis = dx ? 0 : 1, beside = axis ? 1 : W; let taken = 0;
        for (let k = 0, c = y * W + x; k <= clear; k++, c -= dy * W + dx) taken = Math.max(taken, used[axis][c] ? SHARED : used[axis][c - beside] || used[axis][c + beside] ? near * 2 : 0);
        found.push({ cell: y * W + x, dir: out ? dir : (dir + 2) % 4, cost: side + taken + Math.abs(t - mid) / cell * .8, point: dx ? { x: edge, y: t } : { x: t, y: edge } });
      }
    });
    return found;
  };

  // On a large drawing the search heads for the goal more eagerly: quicker, and hardly longer.
  const eager = N > 12000 ? 1.5 : 1.1;
  let across = CROSS;
  const cost = new Float64Array(N * 4).fill(Infinity), from = new Int32Array(N * 4), heap = new Heap(), aim = new Uint8Array(N);
  let touched = [];
  const search = (starts, goals, hard) => {
    for (const t of touched) cost[t] = Infinity;
    touched = []; heap.size = 0;
    const ends = new Map(goals.map(g => [g.cell, g]));
    for (const g of goals) aim[g.cell] = 1;
    // Of equal routes, the one furthest along goes first (the 1e-6 in reach).
    // What is left to pay at best, counting the turns needed to arrive in each allowed direction.
    const sides = Float64Array.from([0, 1, 2, 3].map(d => goals.filter(g => g.dir == d)).filter(l => l.length).map(l => {
      const x = l.map(g => g.cell % W), y = l.map(g => (g.cell / W) | 0);
      return [l[0].dir, Math.min(...x), Math.max(...x), Math.min(...y), Math.max(...y), Math.min(...l.map(g => g.cost))];
    }).flat());
    const rest = (x, y, dir) => {
      let least = Infinity;
      for (let i = 0; i < sides.length; i += 6) {
        const d = sides[i], x0 = sides[i + 1], x1 = sides[i + 2], y0 = sides[i + 3], y1 = sides[i + 4], fee = sides[i + 5];
        const dx = x < x0 ? x0 - x : x > x1 ? x1 - x : 0, dy = y < y0 ? y0 - y : y > y1 ? y1 - y : 0;
        const ahead = d == 0 ? dx : d == 1 ? dy : d == 2 ? -dx : -dy, aside = d & 1 ? dx : dy;
        let turns = 2;
        if (dir == d) turns = ahead < 0 ? 4 : aside ? 2 : 0;
        else if ((dir ^ d) & 1) turns = ahead < 0 || (dir == 0 ? dx : dir == 1 ? dy : dir == 2 ? -dx : -dy) < 0 ? 3 : 1;
        const all = (dx < 0 ? -dx : dx) + (dy < 0 ? -dy : dy) + turns * TURN + fee;
        if (all < least) least = all;
      }
      return least * eager;
    };
    const reach = (t, price, back, h) => { if (cost[t] == Infinity) touched.push(t); cost[t] = price; from[t] = back; heap.push(price + h - price * 1e-6, t, price); };
    starts.forEach((p, i) => { const t = p.cell * 4 + p.dir; if (p.cost < cost[t]) reach(t, p.cost, -1 - i, rest(p.cell % W, (p.cell / W) | 0, p.dir)); });
    let done = Infinity, end = -1;
    while (heap.size) {
      const f = heap.key, g = heap.price, s = heap.pop();
      if (f >= done) break;
      const c = s >> 2, dir = s & 3, y = (c / W) | 0, x = c - y * W;
      if (g > cost[s]) continue;
      if (aim[c]) { const goal = ends.get(c); const total = g + goal.cost + (goal.dir == dir ? 0 : TURN); if (total < done) { done = total; end = s; } }
      for (let d = 0; d < 4; d++) {
        if (d == (dir ^ 2)) continue;
        const nx = x + (d == 0 ? 1 : d == 2 ? -1 : 0), ny = y + (d == 1 ? 1 : d == 3 ? -1 : 0);
        if (nx < 0 || ny < 0 || nx >= W || ny >= H) continue;
        const n = ny * W + nx, axis = d & 1;
        if (solid[n] && hard) continue;
        const next = g + toll[axis][n] + (d == dir ? 0 : TURN) + (used[1 - axis][n] ? across : 0), t = n * 4 + d;
        if (next < cost[t] - 1e-9) reach(t, next, s, rest(nx, ny, d));
      }
    }
    for (const g of goals) aim[g.cell] = 0;
    if (end < 0) return null;
    const cells = []; let s = end;
    for (; ; s = from[s]) { cells.push(s >> 2); if (from[s] < 0) break; }
    return { cells: cells.reverse(), start: starts[-1 - from[s]], goal: ends.get(end >> 2) };
  };
  // The price of each cell, by direction of travel; lines already drawn add to it.
  const toll = [0, 1].map(axis => { const t = new Float64Array(N); for (let y = 0, c = 0; y < H; y++) for (let x = 0; x < W; x++, c++) t[c] = 1 + solid[c] * 60 + rim[axis][c] + (x < inside[0] || x > inside[1] || y < inside[0] || y > inside[2] ? OUTSIDE : 0); return t; });
  const mark = (pts, step) => {
    for (let i = 1; i < pts.length; i++) {
      const a = pts[i - 1], b = pts[i], axis = Math.abs(a.x - b.x) >= Math.abs(a.y - b.y) ? 0 : 1, side = axis ? 1 : W;
      let x = gx(a.x), y = gx(a.y);
      const x1 = gx(b.x), y1 = gx(b.y), sx = Math.sign(x1 - x), sy = Math.sign(y1 - y);
      for (let k = Math.max(Math.abs(x1 - x), Math.abs(y1 - y)); k >= 0; k--) {
        const c = y * W + x;
        if (x >= 0 && y >= 0 && x < W && y < H) {
          const was = used[axis][c]; used[axis][c] += step;
          if (!was != !used[axis][c]) { const by = was ? -1 : 1; toll[axis][c] += by * ALONG; if (c >= side) toll[axis][c - side] += by * near; if (c + side < N) toll[axis][c + side] += by * near; }
        }
        if (axis) y += sy; else x += sx;
      }
    }
  };

  const mid = id => { const b = box.get(id); return [b.x + b.width / 2, b.y + b.height / 2]; };
  const span = e => { const a = mid(e.from), b = mid(e.to); return Math.abs(a[0] - b[0]) + Math.abs(a[1] - b[1]); };
  const order = [...graph.edges].sort((a, b) => span(a) - span(b)), lines = new Map();
  const lift = e => { if (lines.has(e)) { mark(lines.get(e), -1); lines.delete(e); } };
  const keep = (e, pts) => { mark(pts, 1); lines.set(e, pts); e.points = pts.map(p => ({ x: p.x, y: p.y })); };
  const draw = e => {
    lift(e);
    const a = box.get(e.from), b = box.get(e.to);
    let pts;
    if (a == b) {
      const x = a.x + a.width, y = a.y, r = S.edgeNode;
      pts = [{ x, y: y + a.height * .3 }, { x: x + r, y: y + a.height * .3 }, { x: x + r, y: y - r }, { x: x - a.width * .3, y: y - r }, { x: x - a.width * .3, y }];
    } else {
      const starts = ports(a, true, true), goals = ports(b, false, false);
      const found = search(starts, goals, true) || search(starts, goals, false);
      const at = c => ({ x: px(c % W), y: px(Math.floor(c / W)) });
      // Turns land on the grid; the two ends stay exactly on their boxes.
      pts = found ? [found.start.point, ...found.cells.map(at), found.goal.point] : [{ x: mid(a.id)[0], y: mid(a.id)[1] }, { x: mid(b.id)[0], y: mid(b.id)[1] }];
      const neat = straighten(pts, cell);
      pts = shares(neat, lines, cell) ? straighten(pts, 0) : neat;
    }
    keep(e, pts);
  };
  // A second round redoes each line knowing where all the others run. After that,
  // only lines that still cross are redone, and may go further to avoid it.
  order.forEach(draw);
  if (!quick && order.length <= 30) order.forEach(draw);
  across = STRICT;
  if (quick || order.length > 30) crossing(order, lines).flat().filter((e, i, l) => l.indexOf(e) == i).forEach(draw);
  // Two lines in each other's way are lifted together and redrawn, in one order or the other.
  const worth = l => l.reduce((sum, e) => sum + crossing([e], lines, order).length * 60 + price(lines.get(e)), 0);
  const price = pts => { let sum = pts.length * TURN; for (let i = 1; i < pts.length; i++) sum += (Math.abs(pts[i].x - pts[i - 1].x) + Math.abs(pts[i].y - pts[i - 1].y)) / cell; return sum; };
  let tries = quick ? 0 : order.length > 30 ? 12 : 60;
  for (let better = true; better && tries > 0;) {
    better = false;
    for (const pair of crossing(order, lines)) {
      if (tries <= 0) break;
      if (!crossing([pair[0]], lines, [pair[1]]).length) continue;
      const was = pair.map(e => lines.get(e)), before = worth(pair);
      for (const two of [pair, [pair[1], pair[0]]]) {
        tries--;
        for (const e of two) lift(e);
        two.forEach(draw);
        if (worth(pair) < before - 1) { better = true; break; }
        for (const e of two) lift(e);
        pair.forEach((e, i) => keep(e, was[i]));
      }
    }
  }
  // Last, each line is redrawn once among the others, and changed only if that is better.
  if (!quick) for (const e of order) {
    const was = lines.get(e), before = worth([e]);
    lift(e); draw(e);
    if (worth([e]) > before - 1) { lift(e); keep(e, was); }
  }
  // A line that still runs on top of another is drawn again now that all have their place.
  if (!quick) for (const e of order) {
    if (e.from == e.to) continue;
    const was = lines.get(e); lift(e);
    if (!shares(was, lines, cell)) { keep(e, was); continue; }
    draw(e);
    if (shares(lines.get(e), new Map([...lines].filter(([f]) => f != e)), cell)) { lift(e); keep(e, was); }
  }
  fit(graph, box);
}

// Whether a line would run on top of one already drawn.
function shares(p, lines, cell) {
  const over = (a, b, c, d) => Math.min(Math.max(a, b), Math.max(c, d)) - Math.max(Math.min(a, b), Math.min(c, d)) > 1;
  for (const q of lines.values()) for (let i = 1; i < p.length; i++) for (let j = 1; j < q.length; j++) {
    const a = p[i - 1], b = p[i], c = q[j - 1], d = q[j], near = cell / 2;
    if (Math.abs(a.y - b.y) < .01 && Math.abs(c.y - d.y) < .01 && Math.abs(a.y - c.y) < near && over(a.x, b.x, c.x, d.x)) return true;
    if (Math.abs(a.x - b.x) < .01 && Math.abs(c.x - d.x) < .01 && Math.abs(a.x - c.x) < near && over(a.y, b.y, c.y, d.y)) return true;
  }
  return false;
}

// The pairs of lines that cross: one from each list.
function crossing(some, lines, others = some) {
  const pairs = [], on = (v, a, b) => v > Math.min(a, b) + 1 && v < Math.max(a, b) - 1;
  const cross = (p, q) => { for (let i = 1; i < p.length; i++) for (let j = 1; j < q.length; j++) { const a = p[i - 1], b = p[i], c = q[j - 1], d = q[j]; if ((on(c.x, a.x, b.x) && on(a.y, c.y, d.y)) || (on(a.x, c.x, d.x) && on(c.y, a.y, b.y))) return true; } return false; };
  some.forEach((e, i) => others.forEach((f, j) => { if (e != f && (some != others || i < j) && cross(lines.get(e), lines.get(f))) pairs.push([e, f]); }));
  return pairs;
}

// A binary heap in flat arrays: the lowest key comes out first. Grows as needed.
class Heap {
  keys = new Float64Array(4096); items = new Int32Array(4096); prices = new Float64Array(4096); size = 0;
  get key() { return this.keys[0]; }
  get price() { return this.prices[0]; }
  push(key, item, price) {
    if (this.size == this.keys.length) for (const k of ['keys', 'items', 'prices']) { const old = this[k]; this[k] = new old.constructor(old.length * 2); this[k].set(old); }
    const { keys, items, prices } = this;
    let i = this.size++;
    while (i) { const p = (i - 1) >> 1; if (keys[p] <= key) break; keys[i] = keys[p]; items[i] = items[p]; prices[i] = prices[p]; i = p; }
    keys[i] = key; items[i] = item; prices[i] = price;
  }
  pop() {
    const { keys, items, prices } = this, top = items[0], n = --this.size, key = keys[n], item = items[n], price = prices[n];
    let i = 0;
    for (let k = 1; k < n; k = 2 * i + 1) {
      if (k + 1 < n && keys[k + 1] < keys[k]) k++;
      if (key <= keys[k]) break;
      keys[i] = keys[k]; items[i] = items[k]; prices[i] = prices[k]; i = k;
    }
    keys[i] = key; items[i] = item; prices[i] = price;
    return top;
  }
}

// Drops points in the middle of a run and removes the half-cell steps next to the ends.
function straighten(points, cell) {
  const p = points.map(q => ({ ...q }));
  for (let i = 1; i < p.length; i++) {
    const a = p[i - 1], b = p[i], fixed = i == p.length - 1;
    const axis = Math.abs(a.x - b.x) <= Math.abs(a.y - b.y) ? 'x' : 'y';
    if (Math.abs(a[axis] - b[axis]) > cell) continue;
    if (fixed) {
      const was = a[axis];
      for (let k = i - 1; k > 0 && p[k][axis] == was; k--) p[k][axis] = b[axis];
    } else b[axis] = a[axis];
  }
  return p.filter((q, i) => !i || i == p.length - 1 || !((p[i - 1].x == q.x && q.x == p[i + 1].x) || (p[i - 1].y == q.y && q.y == p[i + 1].y)))
    .filter((q, i, a) => !i || Math.abs(q.x - a[i - 1].x) + Math.abs(q.y - a[i - 1].y) > .01);
}

// Moves everything so that boxes and lines start at the origin.
function fit(graph, box) {
  const xs = [0, graph.width], ys = [0, graph.height];
  const points = graph.edges.flatMap(e => e.points);
  for (const p of points) { xs.push(p.x); ys.push(p.y); }
  const x0 = Math.min(...xs), y0 = Math.min(...ys);
  graph.width = Math.max(...xs) - x0; graph.height = Math.max(...ys) - y0;
  for (const b of box.values()) if (b != graph) { b.x -= x0; b.y -= y0; }
  for (const p of new Set(points)) { p.x -= x0; p.y -= y0; }
}
