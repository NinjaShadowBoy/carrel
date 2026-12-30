// A sequence: the participants stand at the back, their lifelines run towards the reader, and time flows forward.
// The current message always passes just in front of the models; older ones slide away.
function seqScene(ir, ctx) {
  const g = new T.Group(), A = art(), P = ir.nodes, Z0 = 1.42, DZ = .66, X = {}, pic = k => k && ir.logos[k] ? ir.logos[k] : null, name = {};
  let x = 0; P.forEach((n, i) => { const w = Math.max(2.2, Math.min(3.6, .9 + n.label.length * .12)); if (i) x += (w + (P[i - 1].slot || w)) / 2; n.slot = w; X[n.id] = x; name[n.id] = n.label; }); const mid = x / 2; for (const k in X) X[k] -= mid; const HW = x / 2 + 1.35, ROWS = Math.max(4.4, Math.min(11, HW * .95, ir.steps.length + .6)), Zend = Z0 + ROWS * DZ;
  g.add(slab(HW * 2, Zend + 1.35, .16, .3, std(A.floor, .85), 0, -.16, (Zend - 1.35) / 2));
  ir.boxes?.forEach((b, i) => { const L = P.filter(n => n.box === i); if (!L.length) return; const a = X[L[0].id] - 1.02, z = X[L.at(-1).id] + 1.02; g.add(slab(z - a, 2.1, .04, .2, std(A.plate[0], .8), (a + z) / 2, 0, .0)); if (b.label) { const t = floorText(b.label, .26, A.soft, { max: z - a - .3 }); t.position.set(a + .15 + t.W / 2, .05, .9); g.add(t); } });
  const nodes = new Map(), picks = [], r0 = [], rail = std(A.cable, .6, .2);
  for (const n of P) {
    const a = actor({ ...n, w: 1.5, d: 1.4, pic: ctx.look.logos === false ? '' : pic(n.logo) }), st = STATE[n.state]; g.add(slab(1.7, 1.5, .06, .18, std(A.tile, .5), X[n.id], .03, 0)); a.g.position.set(X[n.id], .09, 0); a.g.scale.setScalar(n.fit || 1); a.h *= n.fit || 1; a.tick(1.7, .02); if (n.tint) r0.push(n.id); g.add(a.g); const r = rim(1.7, 1.5, .18, n.color, X[n.id], .096, 0, .05), hit = live(new T.Mesh(new T.BoxGeometry(1.7, a.h, 1.5), new T.MeshBasicMaterial({ visible: false }))); hit.material.own = true; hit.position.set(X[n.id], a.h / 2, 0); hit.userData.id = n.id; picks.push(hit); g.add(r, hit);
    for (let z = .85; z < Zend - .1; z += .24) g.add(box(.035, .02, .14, .006, rail, X[n.id], .012, z));
    const lab = ctx.labels.add(`<b>${st ? `<i class="st" style="background:${st[0]}"></i>` : ''}${htm(n.label)}</b>${n.tech ? `<small>${htm(n.tech)}</small>` : ''}`, V(X[n.id], .09 + a.h + .1, 0)); lab.e.onclick = () => ctx.select(n.id); lab.e.dataset.id = n.id; nodes.set(n.id, { n, a, r, lab });
  }
  // rows: each step of the diagram gets a place in time
  const rows = [], frames = [], stack = [], bars = [], open = {}, steps = []; let at = 0, count = 0;
  const out = id => id == null, xo = (id, other) => out(id) ? (other == null || X[other] < 0 ? -HW + .15 : HW - .15) : X[id];
  const span = (...ids) => { for (const f of stack) for (const i of ids) if (i != null) { f.a = Math.min(f.a, X[i]); f.b = Math.max(f.b, X[i]); } };
  for (const s of ir.steps) {
    if (s.t == 'on' && X[s.id] != null) { const L = open[s.id] ??= []; const b = { id: s.id, from: at, to: null, lvl: L.length }; L.push(b); bars.push(b); continue; } if (s.t == 'off') { const b = open[s.id]?.pop(); if (b) b.to = at; continue; }
    if (s.t == 'close') { const f = stack.pop(); if (f) { f.to = at + .55; at += .25; } continue; }
    if (s.t == 'open') { at += .95; const f = { kind: s.kind, label: s.label, from: at, to: null, a: 99, b: -99, lvl: stack.length, cuts: [] }; stack.push(f); frames.push(f); continue; }
    if (s.t == 'else') { at += .8; const f = stack.at(-1); if (f) f.cuts.push({ at, label: s.label }); at += .0; continue; }
    if (s.t == 'create') continue; at += 1; const r = { s, at };
    if (s.t == 'msg') { if ((s.from != null && X[s.from] == null) || (s.to != null && X[s.to] == null)) { at -= 1; continue; } span(s.from, s.to); count++; r.no = count; steps.push({ r, head: `${out(s.from) ? 'Outside' : name[s.from]} → ${out(s.to) ? 'Outside' : name[s.to]}`, text: s.label, tech: s.tech, info: s.info, time: 1.9 + ((s.label?.length || 0) + (s.info?.length || 0)) * .035 }); }
    else if (s.t == 'note') { s.over = s.over.filter(i => X[i] != null); if (!s.over.length) s.over = [P[0].id]; span(...s.over); steps.push({ r, head: s.ref ? 'See also' : 'Note', text: s.label, time: 1.8 + s.label.length * .04 }); } else if (s.t == 'divider' || s.t == 'delay') steps.push({ r, head: s.label || (s.t == 'delay' ? 'Later' : ''), text: '', time: 1.6, soft: true });
    rows.push(r);
  }
  for (const f of frames) { f.to ??= at + .6; if (f.a > f.b) { f.a = -HW + 1; f.b = HW - 1; } } for (const b of bars) b.to ??= at + .4;
  const lane = std(A.cable, .5, .2), v = V(0, 0, 0);
  for (const r of rows) {
    const s = r.s, q = live(new T.Group()); r.g = q; g.add(q); q.visible = false;
    if (s.t == 'msg') {
      const self = s.from === s.to, a = xo(s.from, s.to), b = xo(s.to, s.from), dir = self ? 1 : Math.sign(b - a) || 1, col = s.tint || (s.lost ? COL.red : s.dashed ? COL.teal : s.load == 'coin' ? COL.gold : COL.blue); r.col = col; const y = .1; r.path = route(self ? [V(a + .08, y, -.16), V(a + .85, y, -.16), V(a + .85, y, .16), V(a + .1, y, .16)] : [V(a + dir * .09, y, 0), V(b - dir * (s.lost ? .7 : .09), y, 0)], .12);
      const m = new T.MeshStandardMaterial({ color: col, roughness: .45, metalness: .15 }); m.own = true; r.mat = m; q.add(live(cable(r.path, m, .03, s.dashed)), live(arrow(r.path, m, false, s.async ? .08 : .11))); if (s.both) q.add(live(arrow(r.path, m, true))); if (s.lost) for (const w of [-1, 1]) q.add(live(turn(box(.34, .06, .06, .01, m, b - dir * .52, y, 0), 0, w * PI / 4, 0))); r.x = self ? a + .95 : (a + b) / 2; r.self = self;
      if (s.label || ir.numbered) { r.lab = ctx.labels.add(`${ir.numbered ? `<em>${r.no}</em>` : ''}${htm(s.label)}${s.tech ? `<small>${htm(s.tech)}</small>` : ''}`, V(r.x, 0, 0), 'msg' + (self ? ' self' : ''), 1); }
    } else if (s.t == 'note') { const xs = s.over.map(i => X[i]), a = Math.min(...xs) - .8, b = Math.max(...xs) + .8; q.add(slab(b - a, .5, .06, .08, std(s.ref ? A.plate[1] : '#ffe08a', .8), (a + b) / 2, .03, 0)); r.lab = ctx.labels.add(htm(s.label).replace(/\n/g, '<br>'), V((a + b) / 2, .1, .24), 'note', 1); }
    else { q.add(box(HW * 2 - .5, .03, .035, .01, std(COL.gold, .5), 0, .03, .06), box(HW * 2 - .5, .03, .035, .01, std(COL.gold, .5), 0, .03, -.06)); if (s.label) r.lab = ctx.labels.add(`<b>${htm(s.label)}</b>`, V(0, .1, .12), 'divider', 1); }
    if (r.lab) { r.lab.on = false; r.lab.kind = s.t; const i = steps.findIndex(x => x.r == r); if (i >= 0) { r.lab.e.onclick = () => ctx.jump(i); r.lab.e.dataset.step = i; } }
  }
  const FC = { alt: COL.violet, opt: COL.blue, loop: COL.teal, par: COL.gold, critical: COL.red, break: COL.coral, group: COL.slate, partition: COL.slate };
  for (const f of frames) { const c = FC[f.kind] || COL.slate, m = new T.MeshBasicMaterial({ color: c, transparent: true, opacity: kit.dark ? .13 : .1, depthWrite: false, toneMapped: false }), e = glow(c, 1); m.own = true; f.g = live(new T.Group()); const pad = .95 - f.lvl * .12, w = f.b - f.a + pad * 2, k = (f.a + f.b) / 2 + .0; f.pl = live(turn(mesh(new T.PlaneGeometry(w, 1), m, k, .018 + f.lvl * .003, 0, false), -PI / 2)); f.L = live(mesh(new T.BoxGeometry(.03, .03, 1), e, k - w / 2, .02, 0)); f.R = live(mesh(new T.BoxGeometry(.03, .03, 1), e, k + w / 2, .02, 0)); f.F = live(mesh(new T.BoxGeometry(w, .03, .03), e, k, .02, 0)); f.B = live(mesh(new T.BoxGeometry(w, .03, .03), e, k, .02, 0)); f.g.add(f.pl, f.L, f.R, f.F, f.B); g.add(f.g); f.x = k - w / 2; f.lab = ctx.labels.add(`<b>${f.kind == 'group' || f.kind == 'partition' ? '' : f.kind}</b> ${htm(f.label)}`, V(f.x, 0, 0), 'frag', 1); f.lab.side = -1; f.lab.e.style.setProperty('--c', c); f.lab.on = false; f.g.visible = false; for (const u of f.cuts) { u.m = live(mesh(new T.BoxGeometry(w, .02, .02), e, k, .02, 0)); g.add(u.m); u.lab = ctx.labels.add(`<b>else</b> ${htm(u.label)}`, V(f.x, 0, 0), 'frag', 1); u.lab.side = -1; u.lab.e.style.setProperty('--c', c); u.lab.on = false; } }
  for (const b of bars) { b.m = live(mesh(new T.BoxGeometry(.17, .07, 1), std(P.find(n => n.id == b.id).color, .4, .1), X[b.id] + b.lvl * .09, .045, 0)); g.add(b.m); b.m.visible = false; }
  const tr = traffic(g, 40); let now = 0, goal = 0, cur = null, sent = 0, first = true; const zOf = a => Z0 + (now - a) * DZ, edge = Zend - .25;
  let names = true, shown = 'all'; const hide = r => r.s.t == 'msg' ? shown == 'none' || (shown == 'active' && cur?.r != r) : !names && shown == 'none';
  const put = (lab, on, z, a = 1) => { if (lab.on != on) { lab.on = on; if (on && !lab.w) { lab.e.classList.remove('off'); lab.w = lab.e.offsetWidth; lab.h = lab.e.offsetHeight; } } if (on) { lab.p.z = z; lab.e.style.opacity = a; } };
  const bare = () => !names && shown == 'none';
  bake(g, false);
  return {
    g, tours: steps.length ? [{ name: 'Sequence', steps }] : [], auto: true, az: .04, el: .72, sway: .035, picks, reach: Math.max(6, Math.hypot(HW, Zend / 2) + 1), centre: [0, (Zend - 1.35) / 2],
    points: [V(-HW, -.16, -1.3), V(HW, -.16, -1.3), V(-HW, -.16, Zend), V(HW, -.16, Zend), V(X[P[0].id], 2.35, 0), V(X[P.at(-1).id], 2.35, 0)],
    step(s, i, jump) { cur = s; sent = 0; goal = s ? s.r.at : 0; if (jump) now = goal; for (const [id, o] of nodes) { const on = !s || s.r.s.t != 'msg' || id == s.r.s.from || id == s.r.s.to; o.goal = s && s.r.s.t == 'msg' && on ? 1 : 0; o.lab.e.classList.toggle('dim', !on); } if (s?.r.s.t == 'msg' && s.r.s.from != null) nodes.get(s.r.s.from).a.hit(); if (!s || !ctx.narrow || P.length < 4) return null; const q = s.r.s, xs = (q.t == 'msg' ? [q.from, q.to] : q.over || []).filter(i => X[i] != null).map(i => X[i]); return xs.length ? [Math.min(...xs) - 1, Math.max(...xs) + 1].flatMap(x => [V(x, 0, Z0 + DZ * 4), V(x, 2.2, 0)]) : null; },
    wires: [], plates: [], showLabels(n, l) { names = n; shown = l; for (const o of nodes.values()) o.lab.on = n && !o.n.quiet; },
    pick(id) { for (const [k, o] of nodes) { o.goal = id == k ? 1 : 0; o.lab.e.classList.toggle('dim', !!id && id != k); } if (!id) return null; const n = nodes.get(id)?.n; nodes.get(id)?.a.hit(); return n && { ...n, pic: pic(n.logo), links: ir.steps.filter(s => s.t == 'msg' && (s.from == id || s.to == id) && s.from != null && s.to != null).slice(0, 14).map(s => ({ out: s.from == id, id: s.from == id ? s.to : s.from, name: name[s.from == id ? s.to : s.from], label: s.label, info: s.info })) }; },
    tick(t, dt, calm, look) {
      now = calm ? goal : near(now, goal, 7, dt); if (abs(now - goal) < .003) now = goal; for (const o of nodes.values()) { if (look.models) o.a.tick(t, dt); o.r.material.opacity = near(o.r.material.opacity, (o.goal || (r0.includes(o.n.id) ? .8 : 0)) * (.75 + .25 * sin(t * 4)), 8, dt); }
      for (const r of rows) { const z = zOf(r.at), on = r.at <= goal + .01 && z < edge, isNow = cur?.r == r, fade = isNow ? 1 : Math.max(.25, 1 - (goal - r.at) / (ROWS + 2.5)); r.g.visible = on; r.g.position.z = z; if (r.mat) { const k = isNow ? 1 : .75; r.g.scale.y = k; } if (r.lab) { put(r.lab, on && !hide(r), z + (r.s.t == 'msg' ? (r.self ? .1 : -.06) : .1), fade); if (r.s.t == 'msg') r.lab.p.y = .2; r.lab.e.classList.toggle('now', isNow); r.lab.rank = isNow ? -1 : 1 + (goal - r.at) * .01; } }
      if (!look.traffic && tr.L.length) tr.clear();
      if (cur?.r.path && !calm && look.traffic && cur.r.s.load != 'none' && abs(now - goal) < .25) { sent -= dt; if (sent <= 0 && tr.L.length < 1) { sent = 1.1; const r = cur.r, w = r.path.at.bind(r.path); tr.send({ len: r.path.len, at: (d, o) => { w(d, o); o.z += r.g.position.z; return o; } }, { load: r.s.load, color: r.col, size: 1.5, lift: r.self ? .1 : .35, speed: Math.max(2, r.path.len / .95), end: () => { if (!r.s.lost && r.s.to != null) nodes.get(r.s.to)?.a.hit(); } }); } }
      for (const f of frames) { const a = f.from - .62, b = Math.min(f.to, Math.max(goal, now) + .5), on = a < goal && zOf(f.to) < edge; f.g.visible = on && goal >= f.from; const z1 = Math.min(edge, zOf(a)), z0 = zOf(b), l = Math.max(.01, z1 - z0), c = (z0 + z1) / 2; f.pl.scale.y = l; f.pl.position.z = c; for (const s of [f.L, f.R]) { s.scale.z = l; s.position.z = c; } f.F.position.z = z1; f.F.visible = zOf(a) < edge; f.B.position.z = z0; f.lab.p.y = .06; put(f.lab, f.g.visible && !bare(), z1 - .06); for (const u of f.cuts) { const z = zOf(u.at + .3), k = u.at < goal && z < edge; u.m.visible = k; u.m.position.z = z; u.lab.p.y = .05; put(u.lab, k && !bare(), z - .04); } }
      for (const b of bars) { const z0 = Math.max(Z0 - .1, zOf(Math.min(b.to, goal) + .12)), z1 = Math.min(edge, zOf(b.from)), l = z1 - z0; b.m.visible = b.from <= goal && l > .02; b.m.scale.z = Math.max(.01, l); b.m.position.z = (z0 + z1) / 2; }
      tr.tick(dt, t); if (first) { first = false; ctx.labels.measure(); }
    },
  };
}
