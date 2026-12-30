// Materials, solids and helpers shared by every model.
export const V = (x, y, z) => new T.Vector3(x, y, z), M = {};
export const ease = u => u <= 0 ? 0 : u >= 1 ? 1 : u * u * (3 - 2 * u), lerp = (a, b, u) => a + (b - a) * u, near = (a, b, k, dt) => a + (b - a) * (1 - Math.exp(-k * dt)), sin = Math.sin, cos = Math.cos, PI = Math.PI, abs = Math.abs;
export const wave = (t, s = 1) => .5 + .5 * sin(t * s);
export const kit = { dark: false, redraws: 1e9, mats: new Map() };
export const pal = () => kit.dark
  ? { enamel: '#dfe5ee', steel: '#aeb7c3', shell: '#59626f', deep: '#0f1114', base: '#33415f', wall: '#a3adbd', ink: '#1b2a4a' }
  : { enamel: '#f7f9fc', steel: '#aeb7c3', shell: '#404853', deep: '#14171b', base: '#ffffff', wall: '#f3ece0', ink: '#1b2a4a' };
export const COL = { blue: '#3b82f6', teal: '#17b3a0', gold: '#e0ad3f', coral: '#ee6b5f', violet: '#8b6cf0', green: '#35d07f', red: '#ff3b30', slate: '#7c8aa3' };

export function std(color, rough = .5, metal = 0, o) {
  const key = color + rough + '/' + metal + (o ? JSON.stringify(o) : ''); let m = kit.mats.get(key);
  if (!m) { m = new T.MeshStandardMaterial({ color, roughness: rough, metalness: metal, ...(o || {}) }); if (o?.double) m.side = T.DoubleSide; if (!o || o.double) m.pack = 'solid'; kit.mats.set(key, m); } return m;
}
export const enamel = () => std(pal().enamel, .3, .1), steel = () => std(pal().steel, .25, .95), deep = () => std(pal().deep, .8, .2), shell = () => std(pal().shell, .42, .55), base = () => std(pal().base, .4);
export const glow = (color, k = 1.1) => { const m = new T.MeshBasicMaterial({ color: new T.Color(color).multiplyScalar(k), toneMapped: false }); m.own = true; return m; };
export const lit = (color, k = 1.1) => { const key = 'lit' + color + k; let m = kit.mats.get(key); if (!m) { m = glow(color, k); m.own = false; m.pack = 'lit'; kit.mats.set(key, m); } return m; };
export const glass = (color = '#bfe3ff', op = .28) => { const key = 'glass' + color + op; let m = kit.mats.get(key); if (!m) { m = new T.MeshPhysicalMaterial({ color, roughness: .08, metalness: 0, transparent: true, opacity: op, clearcoat: 1, depthWrite: false, side: T.DoubleSide }); kit.mats.set(key, m); } return m; };

export const mesh = (g, m, x = 0, y = 0, z = 0, cast = true) => { const o = new T.Mesh(g, m); o.position.set(x, y, z); o.castShadow = cast && !m.isMeshBasicMaterial && !m.transparent; o.receiveShadow = o.castShadow; return o; };
// A box with round edges: the corners are shared, and small edges get fewer of them
const SIDES = [[0, 1, 2, -1, 1], [0, -1, 2, 1, 1], [1, 1, 0, 1, -1], [1, -1, 0, 1, 1], [2, 1, 0, 1, 1], [2, -1, 0, -1, 1]];
export function roundBox(w, h, d, r) {
  const s = r > .09 ? 4 : r > .045 ? 3 : r > .014 ? 2 : 1, K = 2 * s + 2, H = [w / 2, h / 2, d / 2], P = new Float32Array(6 * K * K * 3), N = new Float32Array(P.length), U = new Float32Array(6 * K * K * 2), I = []; let v = 0;
  const at = Array.from({ length: K }, (_, i) => i <= s ? [-1, Math.tan(-(1 - i / s) * PI / 4)] : [1, Math.tan((i - s - 1) / s * PI / 4)]);
  for (const [ax, sg, ua, us, vs] of SIDES) {
    const va = 3 - ax - ua, base = v, n = [0, 0, 0];
    for (let j = 0; j < K; j++) for (let i = 0; i < K; i++) { const A = at[i], B = at[j]; n[ax] = sg; n[ua] = A[1] * us; n[va] = B[1] * vs; const l = Math.hypot(...n), c = [0, 0, 0]; c[ax] = sg; c[ua] = A[0] * us; c[va] = B[0] * vs; for (let q = 0; q < 3; q++) { N[v * 3 + q] = n[q] / l; P[v * 3 + q] = c[q] * (H[q] - r) + n[q] / l * r; } U[v * 2] = P[v * 3 + ua] * us / H[ua] / 2 + .5; U[v * 2 + 1] = P[v * 3 + va] * vs / H[va] / 2 + .5; v++; }
    const e = [0, 0, 0], f = [0, 0, 0]; e[ua] = us; f[va] = vs; const turnd = [e[1] * f[2] - e[2] * f[1], e[2] * f[0] - e[0] * f[2], e[0] * f[1] - e[1] * f[0]][ax] * sg > 0;
    for (let j = 0; j < K - 1; j++) for (let i = 0; i < K - 1; i++) { const a = base + j * K + i, b = a + 1, c = a + K, q = c + 1; turnd ? I.push(a, b, q, a, q, c) : I.push(a, q, b, a, c, q); }
  }
  const g = new T.BufferGeometry(); g.setAttribute('position', new T.BufferAttribute(P, 3)); g.setAttribute('normal', new T.BufferAttribute(N, 3)); g.setAttribute('uv', new T.BufferAttribute(U, 2)); g.setIndex(I); return g;
}
export const box = (w, h, d, r, m, x = 0, y = 0, z = 0) => mesh(r > .004 ? roundBox(w, h, d, Math.min(r, w / 2.01, h / 2.01, d / 2.01)) : new T.BoxGeometry(w, h, d), m, x, y, z);
export const cyl = (r0, r1, h, m, x = 0, y = 0, z = 0, s = Math.max(r0, r1) < .035 ? 12 : Math.max(r0, r1) < .1 ? 20 : Math.max(r0, r1) < .3 ? 36 : 56) => mesh(new T.CylinderGeometry(r0, r1, h, s), m, x, y, z);
export const ball = (r, m, x = 0, y = 0, z = 0, s = r < .04 ? 12 : r < .12 ? 20 : 32) => mesh(new T.SphereGeometry(r, s, Math.round(s * .7)), m, x, y, z);
export const pill = (r, l, m, x = 0, y = 0, z = 0) => mesh(new T.CapsuleGeometry(r, l, 6, 18), m, x, y, z);
export const cone = (r, h, m, x = 0, y = 0, z = 0, s = 28) => mesh(new T.ConeGeometry(r, h, s), m, x, y, z);
export const hoop = (R, r, m, x = 0, y = 0, z = 0, flat = false, arc = PI * 2) => { const o = mesh(new T.TorusGeometry(R, r, r < .02 ? 6 : 12, R > .4 ? 64 : R > .12 ? 48 : 28, arc), m, x, y, z); if (flat) o.rotation.x = PI / 2; return o; };
export const lathe = (pts, m, x = 0, y = 0, z = 0, s = 48) => mesh(new T.LatheGeometry(pts.map(p => new T.Vector2(...p)), s), m, x, y, z);
export const flat = (w, h, m, x = 0, y = 0, z = 0) => { const o = mesh(new T.PlaneGeometry(w, h), m, x, y, z, false); o.receiveShadow = false; return o; };
export const tube = (pts, r, m, seg = 40) => mesh(new T.TubeGeometry(new T.CatmullRomCurve3(pts.map(p => V(...p))), seg, r, r < .016 ? 6 : 12), m);
export const rod = (a, b, r, m) => { const p = V(...a), q = V(...b), d = q.clone().sub(p), o = mesh(new T.CylinderGeometry(r, r, d.length(), 14), m); o.position.copy(p).add(q).multiplyScalar(.5); o.quaternion.setFromUnitVectors(V(0, 1, 0), d.normalize()); return o; };
export const shape = (draw, depth, m, bevel = .015, x = 0, y = 0, z = 0) => { const s = new T.Shape(); draw(s); return mesh(new T.ExtrudeGeometry(s, { depth, bevelEnabled: bevel > 0, bevelSize: bevel, bevelThickness: bevel, bevelSegments: 2, curveSegments: 20 }), m, x, y, z - depth / 2); };
export const poly = (...p) => s => { p.forEach((q, i) => i ? s.lineTo(...q) : s.moveTo(...q)); s.closePath(); };
export const group = (x = 0, y = 0, z = 0, ry = 0, ...kids) => { const g = new T.Group(); g.position.set(x, y, z); g.rotation.y = ry; if (kids.length) g.add(...kids); return g; };
export const turn = (o, x = 0, y = 0, z = 0) => { o.rotation.set(x, y, z); return o; };
// Anything that moves by itself, or whose colour changes, is marked: the rest is melted together to draw fast.
export const live = o => { o.userData.live = true; return o; };
export const gear = (R, n, d, m) => { const s = new T.Shape(), r = R * .8; for (let i = 0; i < n; i++) { const a = i / n * PI * 2, k = PI * 2 / n; [[r, 0], [r, .22], [R, .32], [R, .68], [r, .78]].forEach(([q, u], j) => { const x = q * cos(a + k * u), y = q * sin(a + k * u); i || j ? s.lineTo(x, y) : s.moveTo(x, y); }); } s.closePath(); const h = new T.Path(); h.absarc(0, 0, R * .28, 0, PI * 2, true); s.holes.push(h); return mesh(new T.ExtrudeGeometry(s, { depth: d, bevelEnabled: true, bevelSize: .01, bevelThickness: .012, bevelSegments: 1, curveSegments: 10 }), m); };
export const legs = (w, d, h, r, m) => [[-1, -1], [1, -1], [-1, 1], [1, 1]].map(([a, b]) => cyl(r, r, h, m, a * (w / 2 - r * 1.6), h / 2, b * (d / 2 - r * 1.6), 12));

export function paint(w, h, draw) { const c = document.createElement('canvas'); c.width = w; c.height = h; const x = c.getContext('2d'); const t = new T.CanvasTexture(c); t.colorSpace = T.SRGBColorSpace; t.anisotropy = 8; t.draw = (...a) => { x.setTransform(1, 0, 0, 1, 0, 0); draw(x, w, h, ...a); t.needsUpdate = true; }; draw(x, w, h, 0, 0); return t; }
export const rr = (x, a, b, w, h, r, c) => { x.fillStyle = c; x.beginPath(); x.roundRect(a, b, w, h, r); x.fill(); };
export const dot = (x, a, b, r, c) => { x.fillStyle = c; x.beginPath(); x.arc(a, b, r, 0, 7); x.fill(); };
export const words = (x, s, a, b, px, c, w = 600, al = 'left') => { x.font = `${w} ${px}px Figtree,system-ui,sans-serif`; x.textAlign = al; x.textBaseline = 'middle'; x.fillStyle = c; x.fillText(s, a, b); };
// A lit screen: draw(x, w, h, t, pulse) is called a few times a second
export function screen(w, h, draw, { fps = 6, px = 170, x = 0, y = 0, z = 0 } = {}) {
  const tex = paint(Math.round(w * px), Math.round(h * px), draw), m = new T.MeshBasicMaterial({ map: tex, toneMapped: false }); m.own = true; const o = live(flat(w, h, m, x, y, z)); let last = -1;
  // at most a few screens are redrawn in one frame; the others wait for the next one
  o.tick = (t, p) => { const k = Math.floor(t * fps); if (k != last && (last < 0 || kit.redraws > 0)) { last = k; kit.redraws--; tex.draw(t, p); } }; return o;
}
// Many small identical solids, moved together
const _m = new T.Matrix4(), _q = new T.Quaternion(), _e = V(0, 0, 0), _s = V(1, 1, 1), _c = new T.Color(), _y = V(0, 1, 0);
export function swarm(geo, mat, n) {
  const o = live(new T.InstancedMesh(geo, mat, n)); o.castShadow = !mat.isMeshBasicMaterial; o.frustumCulled = false; for (let i = 0; i < n; i++) { o.setMatrixAt(i, _m.makeScale(0, 0, 0)); o.setColorAt(i, _c.set('#ffffff')); }
  o.put = (i, x, y, z, s = 1, ry = 0) => { _q.setFromAxisAngle(_y, ry); _s.set(s, s, s); o.setMatrixAt(i, _m.compose(_e.set(x, y, z), _q, _s)); o.instanceMatrix.needsUpdate = true; };
  o.tint = (i, c, k = 1) => { o.setColorAt(i, _c.set(c).multiplyScalar(k)); o.instanceColor.needsUpdate = true; }; return o;
}

// One material for every plain solid: each corner carries its own colour, roughness and shine, so solids of any colour are drawn together
function plain(kind, double) {
  const key = 'plain' + kind + !!double; let m = kit.mats.get(key); if (m) return m;
  if (kind == 'lit') m = new T.MeshBasicMaterial({ vertexColors: true, toneMapped: false });
  else {
    m = new T.MeshStandardMaterial({ vertexColors: true }); m.customProgramCacheKey = () => 'plain';
    m.onBeforeCompile = s => {
      s.vertexShader = s.vertexShader.replace('#include <common>', '#include <common>\nattribute vec2 finish; varying vec2 vFinish;').replace('#include <begin_vertex>', '#include <begin_vertex>\nvFinish = finish;');
      s.fragmentShader = s.fragmentShader.replace('#include <common>', '#include <common>\nvarying vec2 vFinish;').replace('#include <roughnessmap_fragment>', 'float roughnessFactor = vFinish.x;').replace('#include <metalnessmap_fragment>', 'float metalnessFactor = vFinish.y;');
    };
  }
  if (double) m.side = T.DoubleSide; m.pack = kind; kit.mats.set(key, m); return m;
}
// Melts the still parts together, one mesh for each kind of material. `all` is false for a whole scene: see-through parts then stay apart, to be sorted by distance.
export function bake(root, all = true) {
  root.updateMatrixWorld(true); const inv = root.matrixWorld.clone().invert(), bins = new Map(), later = [], dead = [];
  const walk = o => {
    for (const c of [...o.children]) {
      if (c.userData.live) { later.push(c); continue; } const m = c.material;
      if (c.isMesh && !c.isInstancedMesh && !Array.isArray(m) && !m.own && !c.children.length && (all || !m.transparent || m.pool)) { const k = (m.pack ? m.pack + m.side : m.uuid) + c.castShadow + c.receiveShadow; if (!bins.has(k)) bins.set(k, []); bins.get(k).push(c); } else walk(c);
    }
  }; walk(root);
  const a = V(0, 0, 0), mx = new T.Matrix4(), nm = new T.Matrix4();
  for (const list of bins.values()) {
    const m0 = list[0].material, C = m0.pack; if (list.length < 2) continue; let nv = 0, ni = 0; for (const c of list) { const g = c.geometry, n = g.attributes.position.count; nv += n; ni += g.index ? g.index.count : n; }
    const P = new Float32Array(nv * 3), N = new Float32Array(nv * 3), U = C ? null : new Float32Array(nv * 2), K = C && new Float32Array(nv * 3), F = C && m0.pack != 'lit' && new Float32Array(nv * 2), I = new (nv > 65535 ? Uint32Array : Uint16Array)(ni); let v = 0, i = 0;
    for (const c of list) {
      mx.multiplyMatrices(inv, c.matrixWorld); nm.copy(mx).invert().transpose(); const g = c.geometry, A = g.attributes, p = A.position, n = A.normal, u = A.uv, flip = mx.determinant() < 0, m = c.material, melted = m.vertexColors;
      for (let k = 0; k < p.count; k++) {
        const q = v + k; a.fromBufferAttribute(p, k).applyMatrix4(mx); P[q * 3] = a.x; P[q * 3 + 1] = a.y; P[q * 3 + 2] = a.z; if (n) { a.fromBufferAttribute(n, k).transformDirection(nm); N[q * 3] = a.x; N[q * 3 + 1] = a.y; N[q * 3 + 2] = a.z; }
        if (U && u) { U[q * 2] = u.getX(k); U[q * 2 + 1] = u.getY(k); } if (K) if (melted) { K[q * 3] = A.color.getX(k); K[q * 3 + 1] = A.color.getY(k); K[q * 3 + 2] = A.color.getZ(k); } else { K[q * 3] = m.color.r; K[q * 3 + 1] = m.color.g; K[q * 3 + 2] = m.color.b; }
        if (F) if (melted && A.finish) { F[q * 2] = A.finish.getX(k); F[q * 2 + 1] = A.finish.getY(k); } else { F[q * 2] = m.roughness; F[q * 2 + 1] = m.metalness; }
      }
      const cnt = g.index ? g.index.count : p.count, X = g.index?.array; for (let k = 0; k < cnt; k += 3) { const x = X ? X[k] : k, y = X ? X[k + 1] : k + 1, z = X ? X[k + 2] : k + 2; I[i++] = v + x; I[i++] = v + (flip ? z : y); I[i++] = v + (flip ? y : z); } v += p.count; dead.push(c);
    }
    const g = new T.BufferGeometry(), put = (n, a, s) => a && g.setAttribute(n, new T.BufferAttribute(a, s)); put('position', P, 3); put('normal', N, 3); put('uv', U, 2); put('color', K, 3); put('finish', F, 2); g.setIndex(new T.BufferAttribute(I, 1));
    const m = new T.Mesh(g, m0.pack ? plain(m0.pack, m0.side == T.DoubleSide) : m0); m.castShadow = list[0].castShadow; m.receiveShadow = list[0].receiveShadow; m.renderOrder = list[0].renderOrder; root.add(m);
  }
  for (const c of dead) { c.removeFromParent(); if (!c.geometry.keep) c.geometry.dispose(); }
  if (all) for (const c of later) if (!c.isMesh) bake(c);
  return root;
}
// A soft shadow where a model touches the ground
export function contact(g, w, d) {
  let m = kit.mats.get('contact'); if (!m) { m = new T.MeshBasicMaterial({ map: paint(128, 128, (x, W, H) => { x.clearRect(0, 0, W, H); x.fillStyle = 'rgba(10,26,58,.075)'; for (let i = 0; i < 30; i++) { const q = 3 + i * .95; x.beginPath(); x.roundRect(q, q, W - q * 2, H - q * 2, 32 - i * .8); x.fill(); } }), transparent: true, opacity: kit.dark ? .55 : .34, depthWrite: false, toneMapped: false }); m.pool = true; kit.mats.set('contact', m); }
  const b = new T.Box3(), v = V(0, 0, 0), mx = new T.Matrix4(); g.updateMatrixWorld(true); const inv = g.matrixWorld.clone().invert();
  g.traverse(o => { if (!o.isMesh || o.isInstancedMesh || !o.castShadow) return; mx.multiplyMatrices(inv, o.matrixWorld); const p = o.geometry.attributes.position; for (let i = 0; i < p.count; i++) { v.fromBufferAttribute(p, i).applyMatrix4(mx); if (v.y < .1) b.expandByPoint(v); } });
  if (b.isEmpty()) return; const k = 1 / .74, W = Math.min(w, (b.max.x - b.min.x) * k), D = Math.min(d, (b.max.z - b.min.z) * k), o = flat(W, D, m, 0, .003, 0); o.position.x = Math.max(-(w - W) / 2, Math.min((w - W) / 2, (b.min.x + b.max.x) / 2)); o.position.z = Math.max(-(d - D) / 2, Math.min((d - D) / 2, (b.min.z + b.max.z) / 2)); o.rotation.x = -PI / 2; o.renderOrder = -1; g.add(o);
}
export function wipe(g) { g.traverse(o => { if (o.geometry && !o.geometry.keep) o.geometry.dispose(); for (const m of o.material ? [].concat(o.material) : []) if (m.own) { m.map?.dispose(); m.dispose(); } if (o.isInstancedMesh) o.dispose(); }); }

// Logos
const pics = {};
export function logoPic(logo) { const k = logo.p; if (!pics[k]) { const i = new Image(); i.src = 'data:image/svg+xml;charset=utf-8,' + encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="192" height="192"><path fill="${logo.c}" d="${logo.p}"/></svg>`); i.ready = new Promise(r => { i.onload = i.onerror = r; }); pics[k] = i; } return pics[k]; }
export const initials = s => { const w = (s || '?').replace(/[^\p{L}\p{N} ]/gu, ' ').trim().split(/\s+/).filter(x => !/^(the|of|and|a|de|la|le|du|des|et)$/i.test(x)); return (w.length > 1 ? w[0][0] + w[1][0] : (w[0] || '?').slice(0, 2)).toUpperCase(); };
export function plate(logo, w = .5, text) {
  const g = new T.Group(); g.add(box(w, w, .05, .05, std('#ffffff', .35))); const S = 160; let t = null; const i = logo && logoPic(logo);
  t = paint(S, S, x => { x.fillStyle = '#fff'; x.fillRect(0, 0, S, S); if (i) { if (i.complete && i.naturalWidth) x.drawImage(i, S * .14, S * .14, S * .72, S * .72); } else words(x, text || '?', S / 2, S * .53, S * .46, pal().ink, 700, 'center'); }); if (i && !(i.complete && i.naturalWidth)) i.ready.then(() => t.draw());
  const m = new T.MeshBasicMaterial({ map: t, toneMapped: false }); m.own = true; g.add(live(flat(w * .88, w * .88, m, 0, 0, .0265))); return g;
}
export function sign(logo, w = .42) { const g = new T.Group(), p = plate(logo, w); p.position.y = w / 2 + .1; p.rotation.x = -.16; g.add(p, box(w * .8, .05, .2, .025, std('#c9d0da', .35, .6), 0, .035, -.02)); return g; }
