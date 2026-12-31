// The special lines: @model, @info, @labels, @speed, @camera… They are comments, so other tools ignore them.
import { COLORS } from './catalog.js';
export const NAMED = { orange: '#f08a3c', pink: '#ec6fae', yellow: '#f0c53a', purple: '#8b6cf0', grey: '#7c8aa3', gray: '#7c8aa3', black: '#2b313a', white: '#f4f6fa', cyan: '#2bb8d6', brown: '#a87545', navy: '#1b2a4a' };
export const LOADS = { ball: 'ball', light: 'ball', dot: 'ball', coin: 'coin', money: 'coin', payment: 'coin', letter: 'letter', email: 'letter', mail: 'letter', message: 'letter', page: 'page', document: 'page', file: 'page', report: 'page', box: 'cube', cube: 'cube', package: 'cube', parcel: 'cube', event: 'cube', none: 'none', off: 'none', nothing: 'none' };
const ABOUT = ['model', 'logo', 'state', 'info', 'label', 'color', 'size', 'send', 'attach'], WHOLE = ['flow', 'theme', 'direction', 'title', 'labels', 'speed', 'animate', 'camera', 'traffic', 'play', 'controls', 'logos', 'background', 'spacing', 'layout', 'lines'];
export const SETTINGS = WHOLE.filter(k => k != 'flow');
const SAME = { icon: 'model', shape: 'model', status: 'state', explain: 'info', explanation: 'info', description: 'info', describe: 'info', desc: 'info', details: 'info', tooltip: 'info', note: 'info', name: 'label', rename: 'label', colour: 'color', scale: 'size', payload: 'send', load: 'send', walkthrough: 'flow', tour: 'flow', dark: 'theme', names: 'labels', animation: 'animate', animations: 'animate', motion: 'animate', movement: 'animate', view: 'camera', autoplay: 'play', buttons: 'controls', logo_all: 'logos', bg: 'background', arrangement: 'layout', cables: 'lines', side: 'attach', port: 'attach' };
const ALL = [...ABOUT, ...WHOLE], no = s => /^(off|no|none|false|0|hide|hidden|disabled?|never|stop|stopped)$/i.test(s), yes = s => /^(on|yes|true|1|show|shown|enabled?|always|start|normal|)$/i.test(s), clean = s => s.trim().replace(/^["'`]([\s\S]*)["'`]$/, '$1').trim();
export const START = new RegExp(`^(?:['%#/]+\\s*)?@(?=(?:${[...ALL, ...Object.keys(SAME)].join('|')})\\b)`, 'i');

// One line. Returns false if it is an ordinary comment.
export function order(doc, text, line) {
  const m = text.replace(/^['%#/\s]+(?=@)/, '').match(/^@([\w-]+)\s*[:=]?\s*(.*)$/); if (!m) return false;
  const word = m[1].toLowerCase(), key = ALL.includes(word) ? word : SAME[word], rest = m[2].trim(), look = doc.look, bad = why => doc.warn(line, text, why);
  if (!key) { if (/^(start|end)/.test(word)) return false; bad(`unknown line @${m[1]}. Known: ${ALL.map(k => '@' + k).join(' ')}`); return true; }
  if (ABOUT.includes(key)) { if (!rest) bad(`write @${key} element value`); else if (key == 'logo' && no(clean(rest))) look.logos = false; else doc.orders.push({ line, key, rest, text }); return true; }
  const v = clean(rest), list = v.toLowerCase().replace(/\b(?:no|without)\s+(close[\w-]*)/g, '$1 off').replace(/\b(?:no|without)\s+(?:movement|motion|sway|moving)/g, 'still').split(/\s*[,;+]\s*|\s+and\s+/).filter(Boolean);
  switch (key) {
    case 'title': doc.title = v; break;
    case 'theme': doc.theme = word == 'dark' ? (no(v) ? 'light' : 'dark') : /dark|night|sombre|black/i.test(v) ? 'dark' : 'light'; break;
    case 'layout': { const w = v.toLowerCase(); if (/^(down|top|vertical|bottom)/.test(w)) doc.direction = 'DOWN'; else if (/^(right|left|horizontal)/.test(w)) doc.direction = 'RIGHT'; else { const m = /^(column|layer|normal|flow|default)/.test(w) ? 'layered' : /^tree|^hierarch/.test(w) ? 'tree' : /^(radial|circ|ring|star|round)/.test(w) ? 'radial' : /^(free|force|organic|network|web)/.test(w) ? 'force' : null; if (m) doc.arrange = m; else bad('write @layout columns, tree, radial or free'); } break; }
    case 'lines': if (/^(curv|round|smooth|spline|soft)/i.test(v)) doc.curved = true; else if (/^(square|right|ortho|corner|normal|default)/i.test(v)) doc.curved = false; else bad('write @lines square or curved'); break;
    case 'direction': doc.direction = /^(d|t|v|b)/i.test(v) ? 'DOWN' : 'RIGHT'; break;
    case 'flow': { const f = rest.match(/^(?:([^:>]+?)\s*:\s*)?(.+)$/); doc.flows.push({ line, name: clean(f?.[1] || ''), path: (f?.[2] || '').split(/\s*(?:-+>+|→)\s*/).map(clean).filter(Boolean) }); break; }
    case 'labels': {
      const s = v.toLowerCase(), el = /element|component|node|model|participant/.test(s), co = /connection|arrow|edge|link|message|cable|line/.test(s), hide = /\b(no|not|hide|without|off|none|never|remove)\b/.test(s), only = /\bonly\b/.test(s);
      if (/active|current|step/.test(s)) look.links = 'active'; else if (el || co) { if (hide && !only) { if (el) look.names = false; if (co) look.links = 'none'; } else { look.names = el; look.links = co ? 'all' : 'none'; } }
      else if (hide) { look.names = false; look.links = 'none'; } else if (/^(all|both|everything|on|yes|show|true|always)$/.test(s)) { look.names = true; look.links = 'all'; } else bad('write @labels all, elements, connections, active or none'); break;
    }
    case 'speed': { const n = { stop: 0, stopped: 0, off: 0, 'very slow': .3, slow: .5, slower: .5, half: .5, normal: 1, default: 1, fast: 2, faster: 2, double: 2, 'very fast': 3 }[v.toLowerCase()] ?? (/%$/.test(v) ? parseFloat(v) / 100 : parseFloat(v.replace(',', '.').replace(/^x/i, ''))); if (!(n >= 0)) { bad('write a number: @speed 0.5 is slower, @speed 2 is faster'); break; } if (!n) look.models = look.traffic = false, look.camera = 'still'; else look.speed = Math.min(5, Math.max(.1, n)); break; }
    case 'animate': {
      if (!list.length) break; const set = (p, on) => { if (/model|element|component|icon/.test(p)) look.models = on; else if (/traffic|cable|connection|message|ball|flow/.test(p)) look.traffic = on ? 1 : false; else if (/camera|view|scene/.test(p)) look.camera = on ? 'sway' : 'still'; else return false; return true; };
      let on = true, any = false; const parts = []; for (const p of list) { const w = p.replace(/[:=]/g, ' ').split(/\s+/), o = w.find(x => no(x)) ? false : w.find(x => x && yes(x)) ? true : null, name = w.filter(x => !no(x) && !yes(x)).join(' '); if (!name || /^(all|everything)$/.test(name)) { for (const k of ['model', 'traffic', 'camera']) set(k, o !== false); any = true; continue; } parts.push([name.replace(/\bonly\b/, '').trim(), o]); if (o != null) on = o; if (/only/.test(name)) { for (const k of ['model', 'traffic', 'camera']) set(k, false); } }
      for (const [p, o] of parts) if (!set(p, o ?? on)) bad(`“${p}” is not something that moves. Write @animate models off, @animate traffic off, @animate camera off or @animate off`); break;
    }
    case 'traffic': { const n = { off: false, none: false, no: false, stop: false, few: .4, less: .4, low: .4, slow: .4, normal: 1, on: 1, many: 2.5, more: 2.5, lots: 2.5, high: 2.5, busy: 2.5 }[v.toLowerCase()] ?? (+v > 0 ? Math.min(5, +v) : undefined); if (n === undefined) bad('write @traffic few, normal, many or off'); else look.traffic = n; break; }
    case 'camera': for (let p of list.flatMap(p => p.match(/[a-zà-ü-]+\s*[:=]?\s*(?:-?\d+(?:[.,]\d+)?|(?:on|off|none|no)\b)?/g) || [p])) {
      const n = parseFloat(p.replace(',', '.').match(/-?\d+(\.\d+)?/)?.[0]), w = p.replace(/[:=\d.,-]/g, ' ').trim(); if (/close|follow|walk/.test(p)) { look.close = !/\b(off|none|no)\b/.test(p); continue; } if (!w || /^(on|degrees?|deg|view|from|the|slow|slowly|around|scene)$/.test(w)) continue;
      if (/^(still|fixed|static|stop|off|none|steady|locked)/.test(w)) look.camera = 'still'; else if (/^(orbit|rotate|rotating|spin|turning|turntable|circle|around)/.test(w) && isNaN(n)) look.camera = 'orbit'; else if (/^(sway|gentle|default|normal|drift)/.test(w)) look.camera = 'sway';
      else if (/^(top|above|bird|plan)/.test(w)) { look.height = 80; look.turn = 0; } else if (/^(front|low|eye|face)/.test(w)) { look.height = 22; look.turn = 0; } else if (/^angle/.test(w)) { if (isNaN(n)) { look.height = 45; look.turn = 10; } else look.turn = n; } else if (/^left/.test(w)) look.turn = -(n || 35); else if (/^right/.test(w)) look.turn = n || 35; else if (/^(isometric|iso)/.test(w)) { look.height = 35; look.turn = 45; }
      else if (/^(turn|rotate|rotation|azimuth|side)/.test(w) && !isNaN(n)) look.turn = n; else if (/^(height|tilt|elevation|pitch)/.test(w) && !isNaN(n)) look.height = Math.max(8, Math.min(82, n)); else if (/^zoom/.test(w) && n > 0) look.zoom = Math.max(.3, Math.min(5, n > 10 ? n / 100 : n)); else bad(`“${p.trim()}” is not understood. Write @camera still, sway, orbit, top, front, left, right, turn 30, height 60, zoom 1.5 or closeups off`); } break;
    case 'play': for (const p of clean(rest).split(/\s*,\s*/).filter(Boolean)) if (/^loop|repeat/i.test(p)) { look.loop = true; look.play ??= true; } else if (/^once$/i.test(p)) look.loop = false; else if (no(p) || /^paused?$/i.test(p)) look.play = false; else look.play = yes(p) || /^auto/i.test(p) ? true : p; if (!rest) look.play = true; break;
    case 'controls': look.controls = !no(v); break;
    case 'logos': look.logos = !no(v); break;
    case 'background': { const c = colour(v); if (!c) bad('write a colour name or a code such as #f4efe6'); else look.background = c; break; }
    case 'spacing': { const n = { compact: .7, tight: .7, small: .7, close: .7, normal: 1, wide: 1.5, large: 1.5, big: 1.5, loose: 1.5 }[v.toLowerCase()] ?? parseFloat(v); if (!(n > 0)) bad('write @spacing compact, normal or wide'); else doc.spacing = Math.max(.5, Math.min(3, n)); break; }
  }
  return true;
}
export function colour(v) { const s = String(v).trim().toLowerCase(); return COLORS[s] || NAMED[s] || (/^#([\da-f]{3}|[\da-f]{6})$/.test(s) ? s.length == 4 ? '#' + [...s.slice(1)].map(c => c + c).join('') : s : null); }
export const isDark = c => { const [r, g, b] = [1, 3, 5].map(i => parseInt(c.slice(i, i + 2), 16)); return (r * .3 + g * .59 + b * .11) < 120; };

// Lines about one element, one connection (a -> b) or one message of a sequence (its number)
export function applyOrders(doc, known) {
  const things = [...doc.nodes.values(), ...doc.groups.values()], names = things.flatMap(n => [[n.id, n.id], [n.label, n.id], [n.label?.replace(/\n/g, ' '), n.id]]).filter(x => x[0]).sort((a, b) => b[0].length - a[0].length), msgs = doc.steps.filter(s => s.t == 'msg');
  const take = s => { const q = s.match(/^(["'`[(])(.+?)(["'`\])])/); if (q) { const f = names.find(x => x[0].toLowerCase() == q[2].trim().toLowerCase()); if (f) return [f[1], s.slice(q[0].length)]; } const l = s.toLowerCase(); for (const [t, id] of names) if (l.startsWith(t.toLowerCase()) && /^($|[\s:=,>]|-+>|→|\.+>)/.test(l.slice(t.length))) return [id, s.slice(t.length)]; return null; };
  const value = s => clean(s.replace(/^\s*(?:[:=]|-\s)?\s*/, ''));
  for (const o of doc.orders) {
    const warn = why => doc.warn(o.line, o.text, why); let a = take(o.rest), b = null, to = [], v; const num = !a && o.rest.match(/^(?:message|step|#)?\s*(\d+)\s*[:=.)]?\s+(.+)$/i);
    if (a) { const ar = a[1].match(/^\s*(?:-+>+|\.+>|→|-+)\s*(?=\S)/); if (ar && (b = take(a[1].slice(ar[0].length)))) { to = doc.kind == 'seq' ? msgs.filter(s => s.from == a[0] && s.to == b[0]) : doc.edges.filter(e => e.from == a[0] && e.to == b[0]); if (!to.length && doc.kind != 'seq') to = doc.edges.filter(e => e.from == b[0] && e.to == a[0]); if (!to.length) { warn(`there is no line from “${a[0]}” to “${b[0]}”`); continue; } v = value(b[1]); } else { to = [doc.nodes.get(a[0]) || doc.groups.get(a[0])]; v = value(a[1]); } }
    else if (num) { const s = msgs[num[1] - 1]; if (!s) { warn(doc.kind == 'seq' ? `there are ${msgs.length} messages` : 'message numbers exist only in sequence diagrams'); continue; } to = [s]; b = true; v = value(num[2]); }
    else { warn(`there is no element with this name. Elements: ${known()}`); continue; }
    if (!v) { warn(`a value is missing: @${o.key} element value`); continue; }
    if (b && ['model', 'logo', 'state', 'size'].includes(o.key)) { warn(`@${o.key} is for an element, not for a connection`); continue; }
    if (!b && o.key == 'attach') { warn('@attach is for a connection: @attach a -> b right to left'); continue; }
    if (!b && o.key == 'send') { warn('@send is for a connection: @send a -> b coin'); continue; }
    let x = v; if (['model', 'logo', 'state'].includes(o.key)) x = v.toLowerCase(); else if (o.key == 'info') x = v.replace(/\\n|<br\s*\/?>/gi, '\n'); else if (o.key == 'color') { x = colour(v); if (!x) { warn('write blue, teal, gold, coral, violet, green, red, orange, pink… or a code such as #ff8800'); continue; } }
    else if (o.key == 'attach') { const L = [...v.toLowerCase().matchAll(/\b(left|right|top|bottom|any)\b\s*(\d+(?:\.\d+)?)?\s*(%)?/g)].map(m => m[1] == 'any' ? null : { side: m[1], at: m[2] == null ? .5 : Math.min(1, +m[2] / (m[3] || +m[2] > 1 ? 100 : 1)) }); if (!L.length) { warn('write the sides: @attach a -> b right to left, or right 20% to top'); continue; } x = L; }
    else if (o.key == 'size') { x = { small: .75, tiny: .6, normal: 1, big: 1.4, large: 1.4, huge: 1.9 }[v.toLowerCase()] ?? (/%$/.test(v) ? parseFloat(v) / 100 : parseFloat(v.replace(',', '.'))); if (!(x > 0)) { warn('write a number: @size db 1.5'); continue; } x = Math.max(.5, Math.min(3, x)); } else if (o.key == 'send') { x = LOADS[v.toLowerCase()]; if (!x) { warn(`write one of: ball, coin, letter, page, box, none`); continue; } }
    for (const n of to) if (o.key == 'info') n.info = n.info ? n.info + '\n' + x : x; else if (o.key == 'label') { if (no(x)) n.quiet = true; else { n.label = x; n.quiet = false; } } else n[{ color: 'tint', size: 'scale', send: 'load' }[o.key] || o.key] = x;
  }
}
