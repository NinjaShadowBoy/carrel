// An architecture: plates for the groups, a model on a tile for each element, cables with their traffic.
const htm = s => String(s ?? '').replace(/[&<>"]/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' })[c]);
const STATE = { down: [COL.red, 'down'], busy: [COL.gold, 'busy'], off: [COL.slate, 'off'], new: [COL.teal, 'new'] };
function archScene(ir, ctx) {
  if (ctx.narrow && ir.tall) ir = { ...ir, ...ir.tall };
  const g = new T.Group(), A = art(), [W, D] = ir.size, STEP = .05, deepest = Math.max(-1, ...ir.groups.map(q => q.depth)), top = d => STEP * d, cy = top(deepest + 1) + .06;
  const pic = k => k && ir.logos[k] ? ir.logos[k] : null, name = {}; for (const q of [...ir.nodes, ...ir.groups]) name[q.id] = q.label || q.id;
  const m0 = .75, fl = slab(W + m0 * 2, D + m0 * 2, .16, .3, std(A.floor, .85), 0, -.16, 0); g.add(fl);
  const plates = [], floor = []; for (const q of ir.groups) {
    const x = q.x + q.w / 2, z = q.z + q.d / 2; g.add(slab(q.w, q.d, STEP, .22, std(A.plate[q.depth % 3], .8), x, top(q.depth), z)); const r = rim(q.w, q.d, .22, A.cable, x, top(q.depth + 1) + .002, z, .025); r.material.opacity = .55; g.add(r);
    if (q.info || q.desc) { const h = live(new T.Mesh(new T.BoxGeometry(q.w, STEP, q.d), new T.MeshBasicMaterial({ visible: false }))); h.material.own = true; h.position.set(x, top(q.depth) + STEP / 2, z); h.userData.id = q.id; plates.push([q.depth, h]); g.add(h); } if (q.tint) { r.material.color.set(q.tint); r.material.opacity = 1; }
    if (q.label && !q.quiet) { let tx = q.x + .3; if (pic(q.logo)) { const s = plate(pic(q.logo), .44); s.rotation.x = -PI / 2 + .25; s.position.set(q.x + .5, top(q.depth + 1) + .1, q.z + q.d - .42); g.add(s); tx += .55; } const t = floorText(q.label, .36, A.ink, { max: q.w - (tx - q.x) - .3 }); t.position.set(tx + t.W / 2, top(q.depth + 1) + .006, q.z + q.d - .4); g.add(t); floor.push(t); ctx.labels.titles.push([-.5, .5].flatMap(i => [-.2, .2].map(j => V(t.position.x + i * t.W, t.position.y, t.position.z + j)))); if (q.tech && t.W + q.tech.length * .15 + 1 < q.w) { const u = floorText(q.tech, .24, A.soft, { weight: 500 }); u.position.set(tx + t.W + .2 + u.W / 2, top(q.depth + 1) + .006, q.z + q.d - .37); g.add(u); floor.push(u); } }
  }
  const nodes = new Map(), picks = [];
  for (const n of ir.nodes) {
    const y = top(n.depth), a = actor({ ...n, w: n.w / (n.scale || 1), d: n.d / (n.scale || 1), pic: ctx.look.logos === false ? '' : pic(n.logo) }), st = STATE[n.state]; g.add(slab(n.w, n.d, STEP, .16, std(A.tile, .5), n.x, y, n.z)); a.g.position.set(n.x, y + STEP, n.z); if (n.scale) { a.g.scale.setScalar(n.scale); a.h *= n.scale; } a.tick(1.7, .02); if (n.tint) { a.tint = true; } g.add(a.g);
    const r = rim(n.w, n.d, .16, n.color, n.x, y + STEP + .004, n.z, .05), hit = live(new T.Mesh(new T.BoxGeometry(n.w, a.h, n.d), new T.MeshBasicMaterial({ visible: false }))); hit.material.own = true; hit.position.set(n.x, y + a.h / 2, n.z); hit.userData.id = n.id; picks.push(hit); g.add(r, hit); if (st) { r.material.color.set(st[0]); r.base = .9; } else if (n.tint) r.base = .9;
    const lab = n.label && !n.quiet ? ctx.labels.add(`<b>${st ? `<i class="st" style="background:${st[0]}"></i>` : ''}${htm(n.label)}</b>${n.tech ? `<small>${htm(n.tech.length > 34 ? n.tech.slice(0, 32) + '…' : n.tech)}</small>` : ''}`, V(n.x, y + STEP, n.z + n.d / 2 + .06), '', 0, 1) : null; if (lab) { lab.e.onclick = () => ctx.select(n.id); lab.e.dataset.id = n.id; lab.solid = [-.35, .35].flatMap(i => [-.35, .35].flatMap(j => [0, a.h].map(k => V(n.x + i * n.w, y + k, n.z + j * n.d)))); }
    nodes.set(n.id, { n, a, r, lab, y, still: n.state == 'down' || n.state == 'off', pts: [V(n.x - n.w / 2, y, n.z - n.d / 2), V(n.x + n.w / 2, y, n.z + n.d / 2), V(n.x, y + a.h + .1, n.z), V(n.x, y, n.z + n.d / 2 + .9)] });
  }
  const wires = [], tr = traffic(g, 220), edges = ir.edges.filter(e => e.path).map((e, i) => {
    const mat = new T.MeshStandardMaterial({ color: A.cable, roughness: .5, metalness: .2 }); mat.own = true; const c = route(e.path.map(p => V(p[0], cy, p[1]))), q = { e, c, mat, i, key: '\u0000' + i, wait: i * .37 % 2 }; const h = new T.Group(); h.add(cable(c, mat, .03, e.dashed), arrow(c, mat)); if (e.both) h.add(arrow(c, mat, true)); for (const m of h.children) { live(m); m.castShadow = true; } g.add(h);
    let best = 0, at = c.len / 2; for (let k = 1; k < e.path.length; k++) { const [a, b] = [e.path[k - 1], e.path[k]], l = abs(a[0] - b[0]) * 1.5 + abs(a[1] - b[1]); if (l > best) { best = l; at = 0; q.mid = V((a[0] + b[0]) / 2, cy + .1, (a[1] + b[1]) / 2); } }
    q.mid ||= c.at(at, V(0, 0, 0)); if (e.label || e.tech) { q.lab = ctx.labels.add(`${htm(e.label)}${e.tech ? `<small>${htm(e.tech)}</small>` : ''}`, q.mid, 'edge', 2); q.lab.on = false; q.lab.e.onclick = () => ctx.select(q.key); q.lab.e.dataset.edge = i; } { const f = live(cable(c, new T.MeshBasicMaterial({ visible: false }), .17)); f.material.own = true; f.castShadow = f.receiveShadow = false; f.userData.id = q.key; wires.push(f); g.add(f); } return q;
  });
  const between = (a, b) => edges.find(q => q.e.from == a && q.e.to == b) || edges.find(q => q.e.from == b && q.e.to == a);
  const tours = ir.flows.map(f => ({ name: f.name || 'Walkthrough', steps: f.path.slice(1).map((b, i) => { const a = f.path[i], q = between(a, b); return { from: a, to: b, q, back: q && q.e.from != a }; }) }));
  if (edges.length) tours.push({ name: tours.length ? 'Every connection' : 'Walkthrough', steps: edges.map(q => ({ from: q.e.from, to: q.e.to, q })) });
  for (const t of tours) for (const s of t.steps) { s.head = `${name[s.from]} → ${name[s.to]}`; s.text = s.q ? (s.back ? 'Answer' + (s.q.e.label ? ': ' + s.q.e.label : '') : s.q.e.label) : ''; s.tech = s.q?.e.tech; s.info = s.q?.e.info; s.time = 2.6 + ((s.text?.length || 0) + (s.info?.length || 0)) * .035; }
  let turned = 0, focus = null, shown = 'active', first = null; let names = true; const near2 = id => nodes.get(id);
  const paintAll = () => { for (const [id, o] of nodes) { const on = !focus || focus.ids.has(id); if (o.lab) o.lab.on = names; o.goal = focus && on ? 1 : o.r.base || 0; o.lab?.e.classList.toggle('dim', !on); if (o.lab) o.lab.rank = focus ? on ? -1 : 1 : 0; } for (const q of edges) { const on = focus?.edges.has(q); q.mat.color.set(on || q.e.tint ? q.e.color : A.cable); q.mat.opacity = focus && !on ? .35 : 1; q.mat.transparent = !!focus && !on; if (q.lab) { q.lab.on = shown == 'all' || (shown == 'active' && !!on && (focus.s || focus.edges.size < 4)); q.lab.rank = on ? 0 : 2; q.lab.e.classList.toggle('dim', !!focus && !on); } } ctx.labels.measure(); };
  const send = (q, back, o = {}) => { if (q.e.load == 'none') return; const a = near2(back ? q.e.to : q.e.from), b = near2(back ? q.e.from : q.e.to); if (a?.still || b?.still) o.speed = 0; tr.send(q.c, { load: q.e.load, color: q.e.color, back, end: () => b?.a.hit(), ...o }); };
  const rate = Math.max(1.6, edges.length * .16);
  const lim = () => { const p = [V(-W / 2 - m0, -.16, -D / 2 - m0), V(W / 2 + m0, -.16, -D / 2 - m0), V(-W / 2 - m0, -.16, D / 2 + m0), V(W / 2 + m0, -.16, D / 2 + m0)]; for (const o of nodes.values()) p.push(o.pts[2], o.pts[3]); return p; };
  bake(g, false);
  return {
    g, tours, points: lim(), az: W > D * 1.6 ? .09 : .17, el: .8, sway: .035, reach: Math.max(5, Math.hypot(W, D) / 2 + 1.2), picks,
    step(s, i) { focus = s ? { ids: new Set([s.from, s.to]), edges: new Set(s.q ? [s.q] : []), s, wait: 0, n: 0 } : null; paintAll(); if (!s) return null; near2(s.from)?.a.hit(); const a = near2(s.from), b = near2(s.to), P = [...(a?.pts || []), ...(b?.pts || [])]; if (s.q) for (const p of s.q.c.P) P.push(p); return P.length ? P : null; },
    wires, plates: plates.sort((a, b) => b[0] - a[0]).map(x => x[1]),
    pick(id) { if (!id) { focus = null; paintAll(); return null; }
      if (id[0] == '\u0000') { const q = edges[+id.slice(1)], e = q.e; focus = { ids: new Set([e.from, e.to]), edges: new Set([q]), s: null }; paintAll(); return { label: e.label || `${name[e.from]} ${e.both ? '↔' : '→'} ${name[e.to]}`, tech: e.tech, desc: e.desc, info: e.info, links: [{ out: false, id: e.from, name: name[e.from], label: '' }, { out: true, id: e.to, name: name[e.to], label: '' }] }; }
      const gr = ir.groups.find(q => q.id == id); if (gr) { const inside = n => { for (let p = n.parent; p != null; p = ir.groups.find(q => q.id == p)?.parent) if (p == id) return true; }, L = ir.nodes.filter(inside); focus = { ids: new Set(L.map(n => n.id)), edges: new Set(), s: null }; paintAll(); return { ...gr, links: L.map(n => ({ id: n.id, name: n.label, label: n.tech })) }; } const es = new Set(edges.filter(q => q.e.from == id || q.e.to == id)), ids = new Set([id]); for (const q of es) { ids.add(q.e.from); ids.add(q.e.to); } focus = { ids, edges: es, s: null }; paintAll(); nodes.get(id)?.a.hit(); const n = nodes.get(id)?.n; return n && { ...n, pic: pic(n.logo), links: [...es].map(q => ({ out: q.e.from == id, id: q.e.from == id ? q.e.to : q.e.from, name: name[q.e.from == id ? q.e.to : q.e.from], label: q.e.label, tech: q.e.tech, info: q.e.info })) }; },
    showLabels(n, l) { names = n; shown = l; for (const t of floor) t.visible = n; paintAll(); },
    tick(t, dt, calm, look) {
      const az = ctx.angle(); if (abs(az - turned) > .002) { turned = az; const sx = sin(az), cz = cos(az); for (const o of nodes.values()) if (o.lab) { const k = 1 / Math.max(abs(sx), abs(cz)); o.lab.p.x = o.n.x + sx * k * (o.n.w / 2 + .06); o.lab.p.z = o.n.z + cz * k * (o.n.d / 2 + .06); } }
      if (!first) { first = true; paintAll(); }
      for (const o of nodes.values()) { if (!o.still && look.models) o.a.tick(t, dt); const goal = o.goal || 0; o.r.material.opacity = near(o.r.material.opacity, goal * (focus ? .75 + .25 * sin(t * 4) : 1), 8, dt); }
      if (!look.traffic || calm) { if (tr.L.length) tr.clear(); }
      else if (focus?.s?.q) { focus.wait -= dt; if (focus.wait < 0) { focus.wait = .42; focus.n++; if (focus.n % 6 < 4) send(focus.s.q, focus.s.back, { size: 1.35, speed: Math.max(2.2, focus.s.q.c.len / 1.5) }); } }
      else for (const q of edges) { if (focus && !focus.edges.has(q)) continue; q.wait -= dt; if (q.wait < 0) { q.wait = (focus ? 1 : rate) / look.traffic * (.7 + Math.random() * .6); send(q, q.e.both && Math.random() < .5); } }
      tr.tick(dt, t);
    },
  };
}
