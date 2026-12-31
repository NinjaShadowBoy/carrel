// Camera, light, floor, cables, traffic and labels: what every scene shares.
export const ART = {
  light: { bg: '#ffffff', floor: '#d3dff0', plate: ['#e1e9f6', '#eef3fb', '#d9e3f3'], ink: '#1b2a4a', soft: '#52607a', cable: '#8492a8', tile: '#fbfdff' },
  dark: { bg: '#10192b', floor: '#1b2538', plate: ['#223050', '#2a3a5e', '#22304f'], ink: '#eef2f9', soft: '#b3bfd3', cable: '#5c6b8a', tile: '#2b3a58' },
};
export const art = () => ART[kit.dark ? 'dark' : 'light'];
export function setDark(d) { if (kit.dark == d && kit.mats.size) return; kit.dark = d; for (const m of kit.mats.values()) m.dispose(); kit.mats.clear(); }

export function renderer(canvas) {
  const R = new T.WebGLRenderer({ canvas, antialias: true, alpha: true, powerPreference: 'high-performance' }); R.outputColorSpace = T.SRGBColorSpace; R.toneMapping = 7 /* neutral: keeps the colours */; R.toneMappingExposure = .9; R.shadowMap.enabled = true; R.shadowMap.type = T.PCFShadowMap;
  const pm = new T.PMREMGenerator(R); R.env = pm.fromScene(new T.RoomEnvironment(), .04).texture; return R;
}
export function lights(scene, env, reach = 8, at = [0, 0]) {
  const d = kit.dark, k = new T.DirectionalLight('#ffffff', d ? 2.4 : 2.8), r = new T.DirectionalLight(d ? '#8fb4ff' : '#dfe9ff', d ? 1.8 : .9), S = reach * 1.05;
  k.position.set(at[0] + reach * .6, reach * 1.25, at[1] + reach * .75); k.target.position.set(at[0], 0, at[1]); k.castShadow = true; const px = reach > 5 ? 2048 : 1024; k.shadow.mapSize.set(px, px); Object.assign(k.shadow.camera, { left: -S, right: S, top: S, bottom: -S, near: .5, far: reach * 4 }); k.shadow.bias = -.0004; k.shadow.normalBias = .02 + reach * .0016; k.shadow.radius = 4;
  r.position.set(-7, 5, -6); scene.environment = env; scene.environmentIntensity = d ? .65 : .7; scene.add(k, k.target, r); return k;
}
// A model with its pulse: `hit()` when something reaches it
export function actor(n) {
  const m = (M[n.model] || M.service)({ accent: n.color, logo: n.pic, label: n.label }), g = new T.Group(); m.g.updateMatrixWorld(true); g.add(bake(m.g)); contact(g, n.w || 1.4, n.d || 1.4); if (n.pic && !m.hasLogo) { const s = sign(n.pic, .4); s.position.set((n.w || 1.4) / 2 - .3, 0, (n.d || 1.4) / 2 - .22); g.add(s); }
  const top = new T.Box3().setFromObject(m.g).max.y; m.g.updateMatrixWorld(true);
  return { g, top, h: Math.min(2.1, Math.max(.7, top)), p: 0, hit() { this.p = 1; }, tick(t, dt) { this.p = near(this.p, 0, 2.2, dt); if (this.p < .002) this.p = 0; m.tick(t, dt, this.p); } };
}
export const slabShape = (w, d, r) => { const s = new T.Shape(), a = w / 2, b = d / 2; r = Math.min(r, a, b); s.moveTo(-a + r, -b); s.lineTo(a - r, -b); s.quadraticCurveTo(a, -b, a, -b + r); s.lineTo(a, b - r); s.quadraticCurveTo(a, b, a - r, b); s.lineTo(-a + r, b); s.quadraticCurveTo(-a, b, -a, b - r); s.lineTo(-a, -b + r); s.quadraticCurveTo(-a, -b, -a + r, -b); return s; };
export function slab(w, d, h, r, m, x, y, z) { const g = new T.ExtrudeGeometry(slabShape(w - .03, d - .03, r), { depth: h - .02, bevelEnabled: true, bevelSize: .015, bevelThickness: .01, bevelSegments: 2, curveSegments: 8 }); g.rotateX(-PI / 2); return mesh(g, m, x, y + .01, z); }
export function rim(w, d, r, c, x, y, z, t = .035) { const o = slabShape(w, d, r), i = slabShape(w - t * 2, d - t * 2, Math.max(.02, r - t)); o.holes.push(new T.Path(i.getPoints(8).reverse())); const m = new T.MeshBasicMaterial({ color: c, transparent: true, opacity: 0, depthWrite: false, toneMapped: false }); m.own = true; const q = live(new T.Mesh(new T.ShapeGeometry(o, 8), m)); q.rotation.x = -PI / 2; q.position.set(x, y, z); return q; }
// Writing laid on the floor
export function floorText(text, size, color, { max = 99, weight = 650 } = {}) {
  const px = 64, f = `${weight} ${px}px Figtree,system-ui,sans-serif`, c = document.createElement('canvas'), x = c.getContext('2d'); x.font = f; let s = text; while (s.length > 3 && x.measureText(s).width / px * size > max) s = s.slice(0, -2).trimEnd() + '…'; const w = Math.ceil(x.measureText(s).width) + 8;
  c.width = w; c.height = Math.ceil(px * 1.4); x.font = f; x.fillStyle = color; x.textBaseline = 'middle'; x.fillText(s, 4, c.height / 2); const t = new T.CanvasTexture(c); t.colorSpace = T.SRGBColorSpace; t.anisotropy = 16; const m = new T.MeshBasicMaterial({ map: t, transparent: true, depthWrite: false, toneMapped: false }); m.own = true; const W = w / px * size, H = 1.4 * size, o = live(new T.Mesh(new T.PlaneGeometry(W, H), m)); o.rotation.x = -PI / 2; o.W = W; o.H = H; return o;
}

// ---- cables
export function route(pts, r = .28) {
  const q = [pts[0]]; for (let i = 1; i < pts.length - 1; i++) { const p = pts[i], a = p.clone().sub(pts[i - 1]), b = pts[i + 1].clone().sub(p), k = Math.min(r, a.length() / 2, b.length() / 2); if (k < .01) continue; const s = p.clone().addScaledVector(a.normalize(), -k), e = p.clone().addScaledVector(b.normalize(), k); for (let u = 0; u <= 6; u++) { const t = u / 6; q.push(s.clone().multiplyScalar((1 - t) ** 2).addScaledVector(p, 2 * t * (1 - t)).addScaledVector(e, t * t)); } } q.push(pts.at(-1));
  const P = [q[0]]; for (const p of q) if (p.distanceTo(P.at(-1)) > 1e-3) P.push(p); const D = [0]; for (let i = 1; i < P.length; i++) D.push(D[i - 1] + P[i].distanceTo(P[i - 1]));
  return { P, D, len: D.at(-1), at(d, out) { d = Math.max(0, Math.min(this.len, d)); let i = 1; while (i < D.length - 1 && D[i] < d) i++; return out.copy(P[i - 1]).lerp(P[i], (d - D[i - 1]) / Math.max(1e-6, D[i] - D[i - 1])); } };
}
// One solid for a whole cable; dashed cables are cut into pieces
export function cable(c, mat, r = .03, dashed) {
  const pos = [], nor = [], idx = [], S = 8, seg = (pts) => { const base = pos.length / 3; pts.forEach((p, i) => { const d = (pts[i + 1] || p).clone().sub(pts[i - 1] || p).normalize(), n = V(-d.z, 0, d.x), u = n.clone().cross(d).negate(); if (n.lengthSq() < 1e-6) n.set(1, 0, 0); for (let k = 0; k < S; k++) { const a = k / S * PI * 2, v = n.clone().multiplyScalar(cos(a)).addScaledVector(u, sin(a)); nor.push(v.x, v.y, v.z); pos.push(p.x + v.x * r, p.y + v.y * r, p.z + v.z * r); } }); for (let i = 0; i < pts.length - 1; i++) for (let k = 0; k < S; k++) { const a = base + i * S + k, b = base + i * S + (k + 1) % S; idx.push(a, b, a + S, b, b + S, a + S); } };
  if (!dashed) seg(c.P); else for (let d = 0; d < c.len; d += .26) { const e = Math.min(c.len, d + .15), pts = []; for (let k = 0; k <= 3; k++) pts.push(c.at(lerp(d, e, k / 3), V(0, 0, 0))); if (e - d > .03) seg(pts); }
  const g = new T.BufferGeometry(); g.setAttribute('position', new T.BufferAttribute(new Float32Array(pos), 3)); g.setAttribute('normal', new T.BufferAttribute(new Float32Array(nor), 3)); g.setIndex(idx); const m = new T.Mesh(g, mat); m.material.side = T.DoubleSide; m.castShadow = true; m.receiveShadow = true; return m;
}
export function arrow(c, mat, back, s = .11) { const e = V(0, 0, 0), b = V(0, 0, 0); c.at(back ? 0 : c.len, e); c.at(back ? .12 : c.len - .12, b); const d = e.clone().sub(b).normalize(), o = cone(s * .8, s * 2, mat); o.quaternion.setFromUnitVectors(V(0, 1, 0), d); o.position.copy(e).addScaledVector(d, -s); return o; }

// ---- what travels: balls, coins, letters, pages, boxes
export function traffic(root, max = 160) {
  const white = lit('#ffffff', 1), G = { ball: [new T.SphereGeometry(.07, 14, 10), white], coin: [new T.CylinderGeometry(.13, .13, .04, 24).rotateX(PI / 2), std('#ffffff', .3, .5)], letter: [new T.RoundedBoxGeometry(.26, .17, .035, 2, .012), std('#ffffff', .5)], page: [new T.BoxGeometry(.17, .22, .015), std('#ffffff', .7)], cube: [new T.RoundedBoxGeometry(.17, .17, .17, 2, .03), std('#ffffff', .4)] };
  const S = {}, n = {}; for (const k in G) { const m = live(new T.InstancedMesh(...G[k], max)); m.frustumCulled = false; m.castShadow = k != 'ball'; m.count = 0; m.setColorAt(0, new T.Color('#fff')); root.add(m); S[k] = m; } const L = [], v = V(0, 0, 0), q = new T.Quaternion(), s = V(1, 1, 1), mx = new T.Matrix4(), c = new T.Color(), up = V(0, 1, 0);
  return { L, send(path, o) { if (L.length < max) L.push({ path, speed: 2.2, size: 1, load: 'ball', d: 0, color: '#3b82f6', ...o }); }, clear() { L.length = 0; },
    tick(dt, t) { for (const k in S) n[k] = 0; for (let i = L.length - 1; i >= 0; i--) { const o = L[i]; o.d += dt * o.speed; if (o.d >= o.path.len) { L.splice(i, 1); o.end?.(); continue; } if (o.d < 0) continue; o.path.at(o.back ? o.path.len - o.d : o.d, v); const u = o.d / o.path.len, k = o.size * Math.min(1, u * 9 + .1, (1 - u) * 9 + .2), b = o.load == 'ball'; v.y += b ? .03 : .16 + .02 * sin(t * 5 + i); if (o.lift) v.y += o.lift * sin(u * PI); s.set(k, k, k); q.setFromAxisAngle(up, b ? 0 : o.load == 'coin' ? t * 4 : .35 + .3 * sin(t * 2 + i)); const j = n[o.load]++; S[o.load].setMatrixAt(j, mx.compose(v, q, s)); S[o.load].setColorAt(j, c.set(o.load == 'coin' ? COL.gold : o.load == 'page' || o.load == 'letter' ? '#ffffff' : o.color).multiplyScalar(b ? 1.35 : 1)); } for (const k in S) { S[k].count = n[k]; S[k].instanceMatrix.needsUpdate = true; S[k].instanceColor.needsUpdate = true; } } };
}

// ---- the camera frames a set of points, then follows what it is told to look at
export function framing(cam, ctl) {
  const s = { az: .3, el: .62, sway: .1, orbit: false, spin: 0, zoom: 1, free: false, to: null, from: null, u: 1, pad: { t: 0, r: 0, b: 0, l: 0 } };
  s.solve = (pts, { az = s.az, el = s.el, W, H, pad = s.pad, sway = s.sway } = {}) => {
    const c = V(0, 0, 0), b = new T.Box3().setFromPoints(pts), v = V(0, 0, 0); b.getCenter(c); const kx = 1 - (pad.l + pad.r) / W, ky = 1 - (pad.t + pad.b) / H, lx = s.orbit ? -kx : -1 + 2 * pad.l / W, hx = s.orbit ? kx : 1 - 2 * pad.r / W, ly = s.orbit ? -ky : -1 + 2 * pad.b / H, hy = s.orbit ? ky : 1 - 2 * pad.t / H; cam.clearViewOffset(); cam.aspect = W / H; cam.updateProjectionMatrix(); let d = 20, m = c.clone();
    const dir = q => V(sin(az + q) * cos(el), sin(el), cos(az + q) * cos(el)), right = V(cos(az), 0, -sin(az)), fwd = V(-sin(az), 0, -cos(az)), keep = [cam.position.clone(), cam.quaternion.clone()];
    for (let i = 0; i < 26; i++) { let x0 = 9, x1 = -9, y0 = 9, y1 = -9; for (const q of s.orbit ? [0, 1, 2, 3, 4, 5, 6, 7].map(i => i * PI / 4) : sway ? [-sway, 0, sway] : [0]) { cam.position.copy(m).addScaledVector(dir(q), d); cam.lookAt(m); cam.updateMatrixWorld(); for (const p of pts) { v.copy(p).project(cam); x0 = Math.min(x0, v.x); x1 = Math.max(x1, v.x); y0 = Math.min(y0, v.y); y1 = Math.max(y1, v.y); } } const k = Math.max((x1 - x0) / (hx - lx), (y1 - y0) / (hy - ly)), th = Math.tan(cam.fov * PI / 360) * d; if (!s.orbit) m.addScaledVector(right, ((x0 + x1) / 2 - (lx + hx) / 2) * th * cam.aspect * .8).addScaledVector(fwd, ((y0 + y1) / 2 - (ly + hy) / 2) * th / sin(el) * .8); d *= 1 + (k - 1) * .8; }
    cam.position.copy(keep[0]); cam.quaternion.copy(keep[1]); if (s.orbit) cam.setViewOffset(W, H, (pad.r - pad.l) / 2, (pad.b - pad.t) / 2, W, H); return { m, d: d * 1.02 / s.zoom, az, el };
  };
  s.place = (v, q = 0) => { ctl.target.copy(v.m); cam.position.set(v.m.x + v.d * sin(v.az + q) * cos(v.el), v.m.y + v.d * sin(v.el), v.m.z + v.d * cos(v.az + q) * cos(v.el)); cam.lookAt(v.m); };
  s.go = (v, now) => { s.to = v; s.free = false; if (now || !s.cur) { s.cur = { ...v, m: v.m.clone() }; s.u = 1; } else { s.from = { ...s.cur, m: s.cur.m.clone() }; s.u = 0; } };
  s.grab = () => { s.free = true; };
  s.tick = (t, dt, calm) => { if (s.free || !s.to) { ctl.update(); const o = cam.position.clone().sub(ctl.target), d = o.length(); s.cur = { m: ctl.target.clone(), d, az: Math.atan2(o.x, o.z), el: Math.asin(o.y / d) }; return; } if (s.u < 1) { s.u = calm ? 1 : Math.min(1, s.u + dt / .9); const e = ease(s.u), a = s.from, b = s.to; s.cur = { m: a.m.clone().lerp(b.m, e), d: lerp(a.d, b.d, e), az: lerp(a.az, b.az, e), el: lerp(a.el, b.el, e) }; } else s.cur = { ...s.to, m: s.to.m.clone() }; if (s.orbit && !calm) s.spin += dt * .16; s.place(s.cur, calm ? 0 : s.orbit ? s.spin : s.sway * sin(t * .2)); };
  return s;
}

// Chooses a seat for each name: under its model, slid to a side, above it or beside it, wherever it covers least.
// g: x, y (middle and top of the usual place), w, h, box (the model on the screen), seat (the last choice). titles: names of groups on the floor, to leave readable.
const SEATS = [[0, 0, 0], [-.2, 0, 1], [.2, 0, 1], [0, 1, 2], [-.4, 0, 3], [.4, 0, 3], [-.2, 1, 3], [.2, 1, 3], [0, 2, 5], [-.25, 2, 6], [.25, 2, 6], [-.45, 2, 8], [.45, 2, 8], [-1, 3, 8], [1, 3, 8], [0, 2.5, 8], [-.3, 2.5, 9], [.3, 2.5, 9], [0, 4, 9], [-.3, 4, 10], [.3, 4, 10]];
function seats(G, W, H, titles = []) {
  const spot = (g, k) => { const [a, b] = SEATS[k], x = b == 3 ? a < 0 ? g.box[0] - g.w / 2 - 2 : g.box[2] + g.w / 2 + 2 : Math.max(g.w / 2 + 4, Math.min(W - g.w / 2 - 4, g.x + a * g.w)), y = b == 3 ? (g.box[1] + g.box[3] - g.h) / 2 : b == 2 || b == 4 ? g.box[1] - g.h - (b == 4 ? 22 : 2) : g.y + b * 11; return [x - g.w / 2, y, x + g.w / 2, y + g.h]; };
  const shared = (p, q, m) => Math.max(0, Math.min(p[2], q[2]) - Math.max(p[0], q[0]) + m) * Math.max(0, Math.min(p[3], q[3]) - Math.max(p[1], q[1]) + m);
  const size = q => Math.max(1, (q[2] - q[0]) * (q[3] - q[1]));
  const price = (g, k, p) => {
    let c = SEATS[k][2]; if (p[1] < 2 || p[3] > H - 2 || p[0] < 2 || p[2] > W - 2) c += 40;
    for (const t of titles) { const hid = shared(p, t, 0) / size(t); if (hid > .05) c += 7 + 14 * hid; }
    for (const o of G) { if (o == g) continue; const over = shared(p, o.at, 3); if (over) c += 45 + 60 * over / size(p); const hid = shared(p, o.box, 0) / size(o.box); if (hid > .02) c += 42 * hid + (hid > .35 ? 14 : 0); } return c;
  };
  // Names move one at a time until none gains. A second try starts afresh, and wins only if clearly better.
  const seated = G.some(g => g.fresh === false), stay = seated ? 9 : 2.5, renew = seated ? 45 : 12; // once seated, a name moves only for a good reason
  const settle = (first, held) => {
    G.forEach((g, i) => { g.seat = first[i]; g.at = spot(g, g.seat); });
    for (let pass = 0, moved = true; moved && pass < 6; pass++) {
      moved = false; for (const g of G) {
        if (g == held) continue; let best = price(g, g.seat, g.at) - stay, pick = g.seat; for (let k = 0; k < SEATS.length; k++) { if (k == g.seat) continue; const c = price(g, k, spot(g, k)); if (c < best) { best = c; pick = k; } }
        if (pick != g.seat) { g.seat = pick; g.at = spot(g, pick); moved = true; }
      }
    } return { total: G.reduce((s, g) => s + price(g, g.seat, g.at), 0), seat: G.map(g => g.seat) };
  };
  let best = settle(G.map(g => g.seat ?? 0)); for (const k of seated ? [0] : [0, 8]) { const t = settle(G.map(() => k)); if (t.total < best.total - renew) best = t; }
  // A name stuck in a poor seat tries the others while its neighbours settle around it.
  if (!seated && G.length < 25) for (let i = 0; i < G.length; i++) {
    settle(best.seat); if (price(G[i], G[i].seat, G[i].at) < 9) continue;
    for (let k = 0; k < SEATS.length; k++) { const t = settle(best.seat.map((v, j) => j == i ? k : v), G[i]); if (t.total < best.total - 3) best = t; }
  }
  G.forEach((g, i) => { g.seat = best.seat[i]; g.at = spot(g, g.seat); g.fresh = false; }); return G;
}

// ---- labels: HTML above the canvas; a label that would cover another one moves up
export function labels(layer, cam) {
  const px = v => { const r = devicePixelRatio || 1; return Math.round(v * r) / r; };
  const L = [], v = V(0, 0, 0); let fresh = true, turn = 0; const titles = [];
  return { L, titles, add(html, p, cls = '', rank = 0, side = 0) { const e = document.createElement('div'); e.className = 'tag ' + cls; e.innerHTML = html; layer.append(e); const o = { e, p, o: 0, rank, side, on: true, w: 0, h: 0 }; L.push(o); return o; }, clear() { L.length = titles.length = 0; layer.innerHTML = ''; }, measure() { for (const g of L) { g.w = g.e.offsetWidth; g.h = g.e.offsetHeight; } fresh = true; }, refresh() { fresh = true; },
    // side: 0 above its point, 1 below it (under a model), -1 to its right
    tick(W, H, dt = .03) { const pull = 1 - Math.exp(-dt * 11), done = []; for (const g of L) { if (g.on != g.shown) { g.shown = g.on; g.e.classList.toggle('off', !g.on); } if (!g.on) continue; v.copy(g.p).project(cam); g.x = (v.x + 1) / 2 * W + (g.side < 0 ? g.w / 2 : 0); g.y = (1 - v.y) / 2 * H - (g.side > 0 ? 0 : g.h); if (g.x > -20 && g.x < W + 20) g.x = Math.max(g.w / 2 + 4, Math.min(W - g.w / 2 - 4, g.x)); }
      // names of models take turns choosing a seat; the others keep out of their way
      const frame = (q, pts) => { q[0] = q[1] = 1e9; q[2] = q[3] = -1e9; for (const c of pts) { v.copy(c).project(cam); const x = (v.x + 1) / 2 * W, y = (1 - v.y) / 2 * H; q[0] = Math.min(q[0], x); q[1] = Math.min(q[1], y); q[2] = Math.max(q[2], x); q[3] = Math.max(q[3], y); } return q; };
      const held = L.filter(g => g.on && g.solid); if (held.length && (fresh || turn++ % 12 == 0)) {
        for (const g of held) g.box = frame(g.box || [], g.solid);
        for (const g of seats(held, W, H, titles.map(t => frame([], t)))) { g.sx = (g.at[0] + g.at[2]) / 2 - g.x; g.sy = g.at[1] - g.y; }
      }
      for (const g of held) { const k = fresh ? 1 : pull; g.ox = (g.ox || 0) + (g.sx - (g.ox || 0)) * k; g.o += (g.sy - g.o) * k; done.push({ x: g.x + g.sx, w: g.w, h: g.h, at: g.y + g.sy }); const to = `translate(${px(g.x + g.ox - g.w / 2)}px,${px(g.y + g.o)}px)`; if (to != g.to) g.e.style.transform = g.to = to; }
      // The text of a cable takes the best free place along it: on it, above or below.
      const texts = L.filter(g => g.on && g.spots).sort((a, b) => a.rank - b.rank || b.w * b.h - a.w * a.h);
      if (texts.length && (fresh || turn % 12 == 1)) {
        const shut = [...held.map(g => [g.at[0], g.at[1], g.at[2], g.at[3], 60, 220]), ...held.map(g => [...g.box, 6, 45]), ...titles.map(t => [...frame([], t), 4, 25])], hit = (p, q) => Math.max(0, Math.min(p[2], q[2]) - Math.max(p[0], q[0])) * Math.max(0, Math.min(p[3], q[3]) - Math.max(p[1], q[1]));
        for (const g of texts) {
          let best = Infinity, pick = 0, at = null, k = 0; g.spots.forEach((s, i) => { v.copy(s).project(cam); const x = (v.x + 1) / 2 * W, y = (1 - v.y) / 2 * H; for (const d of [0, -1, 1, -2, 2]) {
            const p = [x - g.w / 2, y - g.h / 2 + d * (g.h / 2 + 5), x + g.w / 2, y + g.h / 2 + d * (g.h / 2 + 5)]; let c = i * 3 + Math.abs(d) * 5 - (!fresh && g.spot == k ? 12 : 0); if (p[0] < 4 || p[2] > W - 4 || p[1] < 4 || p[3] > H - 4) c += 400;
            for (const q of shut) { const o = hit([p[0] - 2, p[1] - 2, p[2] + 2, p[3] + 2], q); if (o) c += q[4] + q[5] * o / (g.w * g.h); } if (c < best) { best = c; pick = k; at = p; } k++;
          } }); g.spot = pick; shut.push([...at, 60, 220]);
        }
      }
      for (const g of texts) { v.copy(g.spots[Math.floor(g.spot / 5)]).project(cam); const d = [0, -1, 1, -2, 2][g.spot % 5], x = (v.x + 1) / 2 * W, y = (1 - v.y) / 2 * H - g.h / 2 + d * (g.h / 2 + 5), k = fresh || g.tx == null ? 1 : pull; g.dx = k == 1 ? 0 : (g.dx || 0) + (g.tx - x) * (g.was == g.spot ? 0 : 1); if (k < 1) { g.dx *= 1 - pull; g.dy = ((g.dy || 0) + (g.was == g.spot ? 0 : g.ty - y)) * (1 - pull); } else g.dy = 0; g.was = g.spot; g.tx = x; g.ty = y; const to = `translate(${px(x + g.dx - g.w / 2)}px,${px(y + g.dy)}px)`; if (to != g.to) g.e.style.transform = g.to = to; }
      for (const g of L.filter(g => g.on && !g.solid && !g.spots).sort((a, b) => a.rank - b.rank || (a.side > 0 ? a.y - b.y : b.y - a.y))) { let y = g.y; for (let k = 0; k < 7; k++) { const c = done.find(d => abs(d.x - g.x) < (d.w + g.w) / 2 + 4 && y < d.at + d.h + 3 && y + g.h > d.at - 3); if (!c) break; y = g.side > 0 ? c.at + c.h + 3.5 : c.at - g.h - 3.5; } g.at = y; done.push(g); const o = y - g.y; g.o = fresh ? o : g.o + (o - g.o) * pull; const to = `translate(${px(g.x - g.w / 2)}px,${px(g.y + g.o)}px)`; if (to != g.to) g.e.style.transform = g.to = to; } fresh = false; } };
}
// On a slow graphics card: sharpness goes first, then the shadows. A step that changes nothing is taken back: the screen itself is slow, not the card.
export function pacer(R, scene, again) {
  const STEPS = [2, 1.5, 1, 1]; let times = [], skip = 60, level = 0, was = 0, from = 0, done = false;
  const shadows = on => { if (R.shadowMap.enabled == on) return; R.shadowMap.enabled = on; scene().traverse(o => { if (o.material) for (const m of [].concat(o.material)) m.needsUpdate = true; }); };
  const real = i => Math.min(devicePixelRatio || 1, STEPS[i]);
  return {
    get ratio() { return real(level); }, get level() { return level; }, get shadows() { return level < 3; },
    tick(ms) {
      if (ms > 1000 || done || skip-- > 0) return; times.push(ms); if (times.length < 60) return; const avg = times.sort((a, b) => a - b)[30]; times = []; skip = 20; // the middle one, so a hiccup does not count
      if (was && avg > was * .92) { level = from; was = 0; done = true; shadows(level < 3); again(); return; }
      was = 0; if (avg < 24) return; from = level; do level++; while (level < 3 && real(level) == real(from)); if (level >= 3) { level = 3; done = from == 3; } if (done || (level == 3 && avg < 38)) { level = Math.min(level, from); done = true; return; } was = avg; shadows(level < 3); again();
    },
  };
}
