import { order, applyOrders, START } from './look.js';
// Reads PlantUML (component, deployment, use case, C4, sequence) and Mermaid (flowchart, C4, architecture, sequence).
// Anything not understood is kept as a warning with its line number: one bad line never stops a diagram.
const ID = '[\\p{L}\\p{N}_$@]+(?:(?:\\.|::)[\\p{L}\\p{N}_]+)*';
const re = (s, f = '') => new RegExp(s, 'u' + f);
const unq = s => (s ?? '').trim().replace(/^"([\s\S]*)"$/, '$1').trim();

export function tidy(raw, hints) {
  let s = unq(raw);
  s = s.replace(/<\$([\w-]+)[^>]*>/g, (_, a) => (hints?.push(a.replace(/_/g, ' ')), '')).replace(/<&([\w-]+)[^>]*>/g, (_, a) => (hints?.push(a.replace(/-/g, ' ')), ''))
    .replace(/\bfa[bsrlk]?:fa-([\w-]+)/g, (_, a) => (hints?.push(a.replace(/-/g, ' ')), ''))
    .replace(/\\n|\\l|\\r|<br\s*\/?>/gi, '\n').replace(/<\/?[a-z][^>\n]*>/gi, '').replace(/&amp;/g, '&').replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&quot;|#quot;/g, '"').replace(/&nbsp;/g, ' ')
    .replace(/\*\*|__|~~|""|`/g, '').replace(/^\s*(?:==+|--+|\.\.+|=)\s*$/gm, '').replace(/^=+\s*/gm, '');
  return s.split('\n').map(l => l.trim()).filter(Boolean).join('\n');
}
// “Orders\n[Java, Spring]\nTakes the orders” gives a name, a technology and a description
function split(text) {
  const out = { label: '', tech: '', desc: '' }, rest = [];
  for (const l of text.split('\n')) {
    const m = l.match(/^[\[«(]([^\]»)]+)[\]»)]$/); if (m && out.label) { const t = m[1].replace(/^(?:container|component|system|person|software system)\s*:?\s*/i, ''); if (t) out.tech ||= t; continue; }
    if (!out.label) { const k = l.match(/^(.+?)\s*\[([^\]]+)\]$/); if (k) { out.label = k[1]; out.tech = k[2]; } else out.label = l; } else rest.push(l);
  }
  if (rest.length && !out.tech && rest.length == 1 && rest[0].length < 34) out.tech = rest[0]; else out.desc = rest.join(' ');
  return out;
}
export function args(s) {
  const out = []; let cur = '', q = false, d = 0;
  for (let i = 0; i < s.length; i++) { const c = s[i]; if (c == '"' && s[i - 1] != '\\') q = !q; if (!q) { if ('([{'.includes(c)) d++; if (')]}'.includes(c)) d--; if (c == ',' && !d) { out.push(cur); cur = ''; continue; } } cur += c; }
  if (cur.trim() || out.length) out.push(cur);
  const pos = [], named = {};
  for (const a of out) { const m = a.trim().match(/^\$(\w+)\s*=\s*([\s\S]*)$/); if (m) named[m[1]] = m[2].trim(); else pos.push(unq(a)); }
  return { pos, named };
}

class Doc {
  constructor(lang) { this.lang = lang; this.kind = 'arch'; this.title = ''; this.nodes = new Map(); this.groups = new Map(); this.edges = []; this.steps = []; this.flows = []; this.stack = []; this.warnings = []; this.orders = []; this.theme = null; this.direction = null; this.boxes = []; this.look = {}; this.spacing = 1; }
  warn(line, text, why) { if (this.warnings.length < 40) this.warnings.push({ line, text: String(text).trim().slice(0, 110), why }); }
  get parent() { return this.stack.at(-1)?.id ?? null; }
  node(id, o = {}) {
    let n = this.nodes.get(id);
    if (!n) { if (this.groups.has(id)) { Object.assign(this.groups.get(id), o.label ? { label: o.label } : {}); return this.groups.get(id); } n = { id, label: '', tech: '', desc: '', shape: '', hints: [], parent: this.parent, ext: false }; this.nodes.set(id, n); }
    for (const k in o) if (k == 'hints') n.hints.push(...o.hints); else if (o[k] != null && o[k] !== '') n[k] = o[k];
    return n;
  }
  group(id, o = {}) { if (this.nodes.has(id) && !this.groups.has(id)) { const n = this.nodes.get(id); this.nodes.delete(id); o = { label: n.label, tech: n.tech, ...o, parent: n.parent }; }
    const g = this.groups.get(id) || { id, label: '', tech: '', desc: '', shape: '', hints: [], parent: this.parent, isGroup: true }; Object.assign(g, o); this.groups.set(id, g); return g; }
  open(g) { this.stack.push(g); } close() { return this.stack.pop(); }
  edge(e) { this.edges.push({ label: '', tech: '', dashed: false, both: false, ...e }); }
}

// ---- C4 macros, the same in PlantUML and Mermaid
function c4(doc, name, raw, opens, line) {
  const { pos, named } = args(raw), a = (i, k) => tidy(named[k] ?? pos[i] ?? ''), N = name.replace(/^C4_?/, '');
  const hints = []; for (const k of ['sprite', 'type']) if (named[k]) { const q = named[k].match(/"([^"]+)"/)?.[1] || named[k]; hints.push(q.replace(/[_\-$]|^img:.*/g, ' ').trim()); }
  let m;
  if ((m = N.match(/^(Person|System|Container|Component)(Db|Queue)?(_Ext)?$/))) {
    const sys = m[1] == 'Person' || m[1] == 'System', id = named.alias ? unq(named.alias) : pos[0]; if (!id) { doc.warn(line, name, 'an identifier is missing'); return true; }
    doc.node(id, { label: a(1, 'label') || id, tech: sys ? '' : a(2, 'techn'), desc: a(sys ? 2 : 3, 'descr'), shape: m[1] == 'Person' ? 'person' : m[2] == 'Db' ? 'database' : m[2] == 'Queue' ? 'queue' : m[1].toLowerCase(), ext: !!m[3], hints });
    if (opens) { const g = doc.group(id); doc.open(g); } return true;
  }
  if (/^(Enterprise_|System_|Container_)?Boundary$/.test(N)) { const g = doc.group(pos[0], { label: a(1, 'label') || pos[0], shape: 'boundary', kind: N[0] == 'B' ? a(2, 'type') : '' }); if (opens) doc.open(g); return true; }
  if (/^(Deployment_)?Node(_[LR])?$/.test(N)) { const o = { label: a(1, 'label') || pos[0], tech: a(2, 'type'), desc: a(3, 'descr'), shape: 'node', hints }; if (opens) doc.open(doc.group(pos[0], o)); else doc.node(pos[0], o); return true; }
  if ((m = N.match(/^(Bi)?Rel(Index)?(_Back)?(_(?:Neighbor|D|Down|U|Up|L|Left|R|Right|Back_Neighbor))?$/))) {
    if (m[2]) pos.shift(); let [f, t] = [unq(named.from ?? pos[0] ?? ''), unq(named.to ?? pos[1] ?? '')]; if (!f || !t) { doc.warn(line, name, 'a relation needs two identifiers'); return true; }
    if (m[3] || /Back/.test(m[4] || '')) [f, t] = [t, f];
    doc.edge({ from: f, to: t, label: a(2, 'label'), tech: a(3, 'techn'), desc: a(4, 'descr'), both: !!m[1], line }); return true;
  }
  if (/^(Lay_|LAYOUT_|SHOW_|HIDE_|Update|Add\w*Tag|AddProperty|SetPropertyHeader|WithoutPropertyHeader|SetDefault|RelStyle|increment|setIndex|Index|UpdateLayoutConfig)/i.test(N)) return true;
  return false;
}

// ---- sequence diagrams, shared parts
function seqDoc(doc) {
  doc.kind = 'seq';
  doc.part = (id, o = {}) => { const n = doc.node(id, o); if (!n.label) n.label = id; if (n.order == null) n.order = doc.nodes.size; return n; };
  return doc;
}

// =================================================================== PlantUML
const KW = 'actor|agent|artifact|boundary|card|circle|cloud|collections|component|control|database|entity|file|folder|frame|hexagon|interface|label|node|package|person|process|queue|rectangle|stack|storage|usecase|action|portin|portout|port|participant|class|object|abstract class|enum|together';
const ARROW = /^\s*(<\|?|<<|\*|o(?=[-.=~])|\+|#|x(?=[-.=~])|\^|\}|0\)?|\(0?|@|\|>)?([-.=~]+)(\[[^\]]*\])?(left|right|up|down|le|ri|do|l|r|u|d)?(\[[^\]]*\])?(?:\(0\)|\(0|0\)|\(|\)|0)?([-.=~]*)(\|?>>?|\*|o(?=[\s"])|\+|#|x(?=\s)|\^|\{|\(0?|0\)?|\)|@)?\s*/;

function prePuml(src, include) {
  // joins calls and brackets written over several lines, removes styles, legends and definitions
  const vars = {}, out = []; let skip = null, line = 0, buf = null, comment = false;
  const lines = src.split(/\r?\n/);
  const push = (n, s) => { for (const k in vars) s = s.replace(re(`(?<![\\p{L}\\p{N}_])${k.replace(/\$/g, '\\$')}(?![\\p{L}\\p{N}_])`, 'g'), () => vars[k]); out.push([n, s]); };
  for (let raw of lines) {
    line++; let s = raw.trim();
    if (comment) { const i = s.indexOf("'/"); if (i < 0) continue; comment = false; s = s.slice(i + 2).trim(); }
    if (buf == null) { s = s.replace(/\/'.*?'\//g, ''); const i = s.indexOf("/'"); if (i >= 0) { comment = true; s = s.slice(0, i).trim(); } }
    if (skip) { if (skip.test(s)) skip = null; continue; }
    if (buf == null) {
      if (!s) continue;
      if (/^'/.test(s) || START.test(s)) { out.push([line, s]); continue; }
      let m;
      if (/^!(unquoted\s+|final\s+)*(procedure|function)/.test(s) && !/!return/.test(s)) { skip = /^!end\s*(procedure|function)/; continue; }
      if (/^!definelong/.test(s)) { skip = /^!enddefinelong/; continue; }
      if (/^<style>/i.test(s)) { skip = /<\/style>/i; continue; }
      if (/^(skinparam\b[^{]*|sprite\s+\S+.*)\{$/.test(s)) { skip = /^\}/; continue; }
      if (/^legend\b/i.test(s)) { skip = /^end\s?legend/i; continue; }
      if (/^(header|footer)\s*$/i.test(s)) { skip = /^end\s?(header|footer)/i; continue; }
      if (/^title\s*$/i.test(s)) { buf = { n: line, s: 'title ', end: /^end\s?title/i, sep: ' ' }; continue; }
      if ((m = s.match(/^!(?:define)\s+(\w+)\s+(.+)$/)) || (m = s.match(/^!(?:global\s+|local\s+)?(\$\w+)\s*\??=\s*(.+)$/))) { if (!/^AWSPuml|^https?:/.test(m[2]) && !/[(+]/.test(m[2])) vars[m[1]] = unq(m[2]); continue; }
      if ((m = s.match(/^!include(?:sub|url|_many|_once)?\s+(.+)$/))) { out.push([line, s]); const more = include?.(m[1].trim()); if (more) for (const x of prePuml(more, null)) if (!/^@|^'/.test(x[1])) out.push([line, x[1]]); continue; }
      if (/^!/.test(s)) continue;
      if (/^note\b[^:]*$/i.test(s) && !/^note\s+"/i.test(s)) { buf = { n: line, s: s + ' : ', end: /^end\s?note/i, sep: '\\n' }; continue; }
      if (/^ref\s+over\b[^:]*$/i.test(s)) { buf = { n: line, s: s + ' : ', end: /^end\s?ref/i, sep: '\\n' }; continue; }
      if (/\[\s*$/.test(s) && re(`^(${KW})\\b`, 'i').test(s)) { buf = { n: line, s: s, end: /^[^\[]*\]/, sep: '\\n', keep: true }; continue; }
    } else if (buf.end) {
      if (buf.end.test(s)) { push(buf.n, buf.keep ? buf.s + s : buf.s); buf = null; } else buf.s += (/( : |title |\[)$/.test(buf.s) ? '' : buf.sep) + s; continue;
    }
    const whole = buf ? buf.s + ' ' + s : s, plain = whole.replace(/"(?:[^"\\]|\\.)*"/g, '""');
    if (/^\$?\w+\s*\(/.test(plain) && (plain.match(/\(/g) || []).length > (plain.match(/\)/g) || []).length && (buf ? line - buf.n < 40 : true)) { buf = { n: buf?.n ?? line, s: whole }; continue; }
    push(buf?.n ?? line, whole); buf = null;
  }
  if (buf) push(buf.n, buf.s);
  return out;
}

function isSeqPuml(L) {
  const body = L.map(x => x[1]).filter(s => !/^['@]/.test(s)), all = body.join('\n');
  if (/^!include.*C4_Sequence/im.test(all)) return true;
  if (/^(participant|activate|deactivate|autonumber|alt|opt|loop|par|critical|return|hide footbox|box|destroy|ref over|newpage)\b/im.test(all) || /^==.*==$/m.test(all) || /^\.\.\..*\.\.\.$/m.test(all)) return true;
  if (/^(component|node|rectangle|package|cloud|folder|frame|storage|artifact|card|agent|usecase|interface|hexagon|stack|file|person|process|label)\b/im.test(all) || /^(Person|System|Container|Component|Deployment_Node|Node|Boundary)\w*\s*\(/m.test(all) || /^\[[^\]\->]+\]/m.test(all) || /^\([^)]+\)/m.test(all) || /[-.]>\s*(\[[^\]]+\]|\([^)]+\))/m.test(all) || /\{\s*$/m.test(all)) return false;
  return /^\S+\s*(<|<<|x|o)?-+[^\s]*(>|>>)?\s*\S+\s*(\+\+|--)?\s*:/m.test(all) || /^("[^"]+"|[\p{L}\p{N}_]+)\s*(->|-->|->>|<-|<--)\s*/mu.test(all);
}

function operand(s) {
  s = s.replace(/^\s+/, ''); let m;
  if ((m = s.match(/^\(\)\s*("[^"]+"|[\p{L}\p{N}_]+)/u))) return { id: unq(m[1]), shape: 'interface', n: m[0].length };
  if ((m = s.match(/^\[([^\]]+)\]/))) return { id: m[1].trim(), shape: 'component', n: m[0].length };
  if ((m = s.match(/^\((?!0?\))([^)]+)\)/))) return { id: m[1].trim(), shape: 'usecase', n: m[0].length };
  if ((m = s.match(/^:([^:]+):/))) return { id: m[1].trim(), shape: 'actor', n: m[0].length };
  if ((m = s.match(/^"([^"]+)"/))) return { id: m[1], shape: '', n: m[0].length };
  if ((m = s.match(re('^' + ID)))) return { id: m[0], shape: '', n: m[0].length };
  return null;
}
const wrapId = o => { const t = tidy(o.id), p = split(t); return { ...p, shape: o.shape }; };

function declaration(doc, s, line) {
  // component "A name" as id <<kind>> #colour { … also: component id [text] and component [A name] as id
  const m = s.match(re(`^(?:(${KW})(?:/)?\\b\\s*)?([\\s\\S]*)$`, 'i')); let kw = (m[1] || '').toLowerCase(), rest = m[2].trim();
  const opens = /\{\s*$/.test(rest) && !/\{[^}]*\}\s*$/.test(rest); rest = rest.replace(/\{\s*\}?\s*$/, '').trim();
  const hints = []; rest = rest.replace(/<<\s*([^>]+?)\s*>>/g, (_, x) => { hints.push(x.replace(/^\$/, '').replace(/[_-]/g, ' ').split(',')[0]); return ''; });
  rest = rest.replace(/\[\[.*?\]\]/g, '').replace(/\s\$[\w-]+/g, '').replace(/\s#[\w#|\\/;:.\-]+\s*$/g, '').replace(/^#[\w]+\s*$/, '').trim();
  if (kw == 'together') { doc.open({ id: doc.parent, soft: true }); return true; }
  if (!kw && !/^(\[|\(|:|\(\))/.test(rest)) return false;
  let shape = kw, label = '', id = '', body = '', x;
  if ((x = rest.match(/^\(\)\s*(.*)$/))) { shape = 'interface'; rest = x[1]; }
  if ((x = rest.match(/^"([^"]*)"\s*(?:as\s+("[^"]+"|\S+))?/s))) { label = x[1]; id = unq(x[2]) || x[1]; }
  else if ((x = rest.match(/^\[([^\]]*)\]\s*(?:as\s+(\S+))?/s))) { label = x[1]; id = x[2] || x[1].trim(); shape ||= 'component'; }
  else if ((x = rest.match(/^\(([^)]*)\)\s*(?:as\s+\(?([^\s)]+)\)?)?/s))) { label = x[1]; id = x[2] || x[1].trim(); shape ||= 'usecase'; }
  else if ((x = rest.match(/^:([^:]*):\s*(?:as\s+(\S+))?/s))) { label = x[1]; id = x[2] || x[1].trim(); shape ||= 'actor'; }
  else if ((x = rest.match(re(`^(${ID}|[^\\s\\[{]+)\\s*(?:as\\s+("[^"]*"|\\[[^\\]]*\\]|\\([^)]*\\)|:[^:]*:|\\S+))?\\s*(?:\\[([\\s\\S]*)\\])?$`)))) {
    if (x[2] && /^["[(:]/.test(x[2])) { id = x[1]; label = x[2].replace(/^["[(:]|["\]):]$/g, ''); } else if (x[2]) { id = x[2]; label = x[1]; } else { id = x[1]; label = x[3] || ''; }
    if (x[3]) label = x[3];
  } else if (opens && !rest) { id = `group${doc.groups.size + 1}`; label = ' '; } else return false;
  const o = split(tidy(label || id, hints)); o.shape = { portin: 'interface', portout: 'interface', port: 'interface', class: 'component', object: 'component', 'abstract class': 'component', enum: 'component' }[shape] || shape; o.hints = hints;
  if (opens) { const g = doc.group(id, { ...o, label: label == ' ' ? '' : o.label }); doc.open(g); } else doc.node(id, o);
  return true;
}

function edgePuml(doc, s, line) {
  const a = operand(s); if (!a) return false; let r = s.slice(s.length - s.trimStart().length + a.n).trimStart(), m;
  const card = r.match(/^"([^"]*)"\s*(?=[<*o+#x^}0(@|]*[-.=~])/); if (card) r = r.slice(card[0].length);
  m = r.match(ARROW); if (!m || (m[2] + (m[6] || '')).length < 1) return false;
  if (!m[1] && !m[7] && (m[2] + m[6]).length < 2 && !/^\s*[-.]\s/.test(r)) return false;
  r = r.slice(m[0].length); const c2 = r.match(/^"([^"]*)"\s+(?=[\p{L}\p{N}_[(:"])/u); if (c2) r = r.slice(c2[0].length);
  const b = operand(r); if (!b) return false; r = r.slice(b.n).trim();
  r = r.replace(/^<<[^>]*>>/, '').trim(); const lab = r.match(/^(?:#[^\s:]+\s*)?:\s*([\s\S]*)$/); if (r && !lab && !/^#/.test(r)) return false;
  for (const o of [a, b]) { const known = doc.nodes.has(o.id) || doc.groups.has(o.id); const same = !known && [...doc.nodes.values()].find(n => n.label == o.id); if (same) o.id = same.id; else if (!known) doc.node(o.id, wrapId(o)); }
  const left = m[1], right = m[7], back = !!left && !right, st = (m[3] || '') + (m[5] || '') + (r.match(/^#\S+/)?.[0] || '');
  const parts = tidy(lab?.[1] || '').split('\n'); let tech = ''; if (parts.length > 1 && /^\[.*\]$/.test(parts.at(-1))) tech = parts.pop().slice(1, -1);
  if (/hidden/.test(st)) return true;
  doc.edge({ from: back ? b.id : a.id, to: back ? a.id : b.id, label: parts.join(' '), tech, both: !!left && !!right, dashed: /[.~]/.test(m[2] + (m[6] || '')) || /dashed|dotted/.test(st), line });
  return true;
}

export function parsePuml(src, { include, extra } = {}) {
  const doc = new Doc('PlantUML'), L = prePuml(src, include), seq = isSeqPuml(L); doc.extra = extra; if (seq) seqDoc(doc);
  const text = L.map(x => x[1]).join('\n');
  if (/^@start(mindmap|wbs|gantt|json|yaml|salt|ebnf|regex|chen|board|chronology|files)/im.test(text)) { doc.unsupported = text.match(/^@start(\w+)/im)[1]; return doc; }
  if (!seq && (/^(start|stop)\s*$/m.test(text) && /^:.*;$/m.test(text))) { doc.unsupported = 'activity'; return doc; }
  if (!seq && /^\s*(abstract\s+|static\s+)?(class|enum)\s+[\w"]/m.test(text)) { doc.unsupported = 'class'; return doc; }
  if (!seq && /^\[\*\]\s*-/m.test(text)) { doc.unsupported = 'state'; return doc; }
  let auto = 0;
  for (const [line, s] of L) {
    let m;
    if (/^'/.test(s) || START.test(s)) { order(doc, s, line); continue; }
    if (/^@(start|end)uml/.test(s)) { continue; }
    if (/^!include/.test(s)) continue;
    if ((m = s.match(/^title\s+(.+)$/i))) { doc.title ||= tidy(m[1]).replace(/\n/g, ' '); continue; }
    if (/^left to right direction/i.test(s)) { doc.hint = 'RIGHT'; continue; }
    if (/^(top to bottom direction|skinparam|hide|show|scale|header|footer|caption|center|left|right (?:header|footer)|allowmixing|sprite|remove|restore|mainframe|newpage|page|set separator|ignore newpage|autoactivate)\b/i.test(s)) continue;
    if ((m = s.match(/^\$?(\w+)\s*\(([\s\S]*)\)\s*(\{)?\s*$/)) && /^[A-Z]/.test(m[1])) {
      if (seq && /^(Bi)?Rel/.test(m[1])) { const e = doc.edges.length; c4(doc, m[1], m[2], false, line); const x = doc.edges[e]; if (x) { doc.edges.length = e; doc.part(x.from); doc.part(x.to); doc.steps.push({ t: 'msg', from: x.from, to: x.to, label: x.label, tech: x.tech, line }); } continue; }
      if (c4(doc, m[1], m[2], !!m[3], line)) { if (seq) for (const n of doc.nodes.values()) n.order ??= doc.nodes.size; continue; }
      const { pos, named } = args(m[2]); // icon macros such as Lambda(id, "Label", "tech")
      if (pos.length >= 2 || named.label) { const hint = m[1].replace(/^(AWS|Azure|GCP)/, '').replace(/_/g, ' ').replace(/([a-z])([A-Z])/g, '$1 $2'); const o = { label: tidy(named.label ?? pos[1]).replace(/\n/g, ' ') || pos[0], tech: tidy(pos[2] ?? ''), desc: tidy(pos[3] ?? ''), hints: [hint], shape: 'component' }; if (/group|boundary|cloud|vpc|region|account|subnet|zone/i.test(m[1]) && m[3]) doc.open(doc.group(pos[0], { ...o, shape: 'boundary' })); else { doc.node(pos[0], o); if (seq) doc.part(pos[0]); } continue; }
    }
    if (seq ? seqPuml(doc, s, line) : false) continue;
    if (!seq) {
      if (/^\}/.test(s)) { doc.close(); continue; }
      if (s == '{') { continue; }
      if (/^(end\s?note|end|endif|fork|split|partition)\b/i.test(s)) continue;
      if ((m = s.match(/^note\s+(?:(left|right|top|bottom)(?:\s+of\s+("[^"]+"|\[[^\]]+\]|\([^)]+\)|\S+))?)\s*(?:#\w+)?\s*:\s*([\s\S]*)$/i))) { const id = m[2] ? m[2].replace(/^["[(]|["\])]$/g, '') : [...doc.nodes.keys()].at(-1); const n = doc.nodes.get(id) || doc.groups.get(id); if (n) n.note = [n.note, tidy(m[3])].filter(Boolean).join('\n'); continue; }
      if ((m = s.match(/^note\s+(?:"([^"]*)"\s+as\s+(\S+)|as\s+(\S+)\s*:\s*([\s\S]*))/i))) { const t = tidy(m[1] ?? m[4]); doc.node(m[2] || m[3], { label: t.split('\n')[0].slice(0, 40), desc: t, shape: 'note' }); continue; }
      if (/^note\b/i.test(s)) continue;
      if (edgePuml(doc, s, line)) continue;
      if (declaration(doc, s, line)) continue;
      if (doc.nodes.has(s)) continue;
      if (/^[+\-#~]?\s*[\w<>[\], ]+(\(.*\))?(\s*:\s*\S+)?$/.test(s) && doc.stack.length) continue; // members of a class
    }
    doc.warn(line, s, 'this line was not understood and was skipped');
  }
  return finish(doc);
}

const SEQARROW = /^\s*(<<?|\/\/?|\\\\?|x|o)?(-+)(\[[^\]]*\])?(-*)(>>?|\/\/?|\\\\?)?([xo](?=\s|\]|"))?\s*/;
function seqPuml(doc, s, line) {
  let m; const S = doc.steps, id = x => unq(x);
  if ((m = s.match(re(`^(create\\s+)?(participant|actor|boundary|control|entity|database|collections|queue)\\s+(.+)$`, 'i'))) && !/^[<\->]/.test(m[3])) {
    let r = m[3], ord = r.match(/\border\s+(-?\d+)/); r = r.replace(/\border\s+-?\d+/, ''); const hints = [];
    r = r.replace(/<<\s*([^>]+?)\s*>>/g, (_, x) => { hints.push(x.split(',').at(-1).trim()); return ''; }).replace(/\s#\w+\s*$/, '').trim(); let label = r, key = r, x;
    if ((x = r.match(/^("[^"]*"|\S+)\s+as\s+("[^"]*"|\S+)$/))) { if (x[2][0] == '"') { key = unq(x[1]); label = unq(x[2]); } else { key = x[2]; label = unq(x[1]); } } else if ((x = r.match(/^(\S+)\s*\[([\s\S]*)\]$/))) { key = x[1]; label = x[2]; } else key = label = unq(r);
    const k = m[2].toLowerCase(); doc.part(key, { ...split(tidy(label, hints)), shape: { participant: 'participant', boundary: 'participant', control: 'participant', entity: 'participant' }[k] || k, hints, box: doc.box }); if (ord) doc.nodes.get(key).order = +ord[1] * 100 + 1000 * 0 + .5; if (m[1]) S.push({ t: 'create', id: key }); return true;
  }
  if ((m = s.match(/^create\s+(\S+)$/i))) { doc.part(id(m[1])); return true; }
  if ((m = s.match(/^box\b\s*("[^"]*")?/i))) { doc.box = doc.boxes.push({ label: tidy(m[1] || '') }) - 1; return true; } if (/^end\s?box/i.test(s)) { doc.box = undefined; return true; }
  if ((m = s.match(/^(activate|deactivate|destroy)\s+("[^"]+"|\S+)/i))) { S.push({ t: /^a/i.test(m[1]) ? 'on' : 'off', id: id(m[2]) }); return true; }
  if ((m = s.match(/^return\b\s*(.*)$/i))) { S.push({ t: 'return', label: tidy(m[1]).replace(/\n/g, ' ') }); return true; }
  if ((m = s.match(/^(alt|opt|loop|par2?|break|critical|group|partition)\b\s*(.*)$/i))) { S.push({ t: 'open', kind: m[1].toLowerCase().replace('par2', 'par'), label: tidy(m[2].replace(/^#\w+(\s#\w+)?/, '')) }); return true; }
  if ((m = s.match(/^else\b\s*(.*)$/i))) { S.push({ t: 'else', label: tidy(m[1].replace(/^#\w+/, '')) }); return true; }
  if (/^end\s*$/i.test(s)) { S.push({ t: 'close' }); return true; }
  if ((m = s.match(/^==+\s*(.*?)\s*==+$/))) { S.push({ t: 'divider', label: tidy(m[1]) }); return true; }
  if ((m = s.match(/^\.\.\.+(?:\s*(.*?)\s*\.\.\.+)?$/))) { S.push({ t: 'delay', label: tidy(m[1] || '') }); return true; }
  if (/^\|\|/.test(s)) return true; if (/^autonumber/i.test(s)) { doc.numbered = !/stop/i.test(s); return true; }
  if ((m = s.match(/^[hr]?note\s+(left|right|over|across)\b\s*(?:of\s+)?([^:#]*?)\s*(?:#\w+)?\s*:\s*([\s\S]*)$/i)) || (m = s.match(/^(ref)\s+over\s+([^:]*?)\s*:\s*([\s\S]*)$/i))) { S.push({ t: 'note', ref: m[1] == 'ref', over: (m[2] || '').split(',').map(id).filter(Boolean), label: tidy(m[3]) }); return true; }
  // messages
  let r = s.replace(/^&\s*/, '').replace(/^\{\w+\}\s*/, ''), a, b; const par = /^&/.test(s);
  if ((m = r.match(/^[\[?](?=[-<xo\\/])/))) { a = null; r = r.slice(1); } else { const o = operand(r); if (!o) return false; a = o.id; r = r.trimStart().slice(o.n); }
  m = r.match(SEQARROW); if (!m || (!m[1] && !m[5] && !m[6])) return false; r = r.slice(m[0].length);
  if (/^[\]?](?=\s|:|$)/.test(r)) { b = null; r = r.slice(1); } else { const o = operand(r); if (!o) return false; b = o.id; r = r.slice(o.n); }
  const act = r.match(/^\s*((?:\+\+|--|\*\*|!!)(?:\s*(?:\+\+|--|\*\*|!!))?)/); if (act) r = r.slice(act[0].length); r = r.replace(/^\s*#\w+/, ''); const lab = r.match(/^\s*:\s*([\s\S]*)$/); if (r.trim() && !lab) return false;
  const back = !!m[1] && !/^[xo]$/.test(m[1]) && !m[5]; if (back) [a, b] = [b, a]; const resolve = x => { if (x == null) return null; if (!doc.nodes.has(x)) { const k = [...doc.nodes.values()].find(n => n.label == x); if (k) return k.id; doc.part(x, { ...split(tidy(x)), shape: 'participant' }); } return x; }; [a, b] = [resolve(a), resolve(b)];
  S.push({ t: 'msg', from: a, to: b, label: tidy(lab?.[1] || '').replace(/\n/g, ' '), dashed: (m[2] + m[4]).length > 1, async: />>|\\|\//.test(m[5] || '') || /<<|\\|\//.test(m[1] || ''), lost: m[6] == 'x' || m[1] == 'x', par, line });
  if (act) { if (/\+\+/.test(act[1])) S.push({ t: 'on', id: b }); if (/--|!!/.test(act[1])) S.push({ t: 'off', id: a }); }
  return true;
}

// =================================================================== Mermaid
export const MERMAID = /^(graph|flowchart(?:-elk)?|sequenceDiagram|C4Context|C4Container|C4Component|C4Dynamic|C4Deployment|architecture(?:-beta)?|classDiagram(?:-v2)?|stateDiagram(?:-v2)?|erDiagram|gantt|pie|journey|gitGraph|mindmap|timeline|quadrantChart|requirementDiagram|sankey(?:-beta)?|xychart(?:-beta)?|block(?:-beta)?|packet(?:-beta)?|kanban)\b/;

export function parseMermaid(src, { extra } = {}) {
  const doc = new Doc('Mermaid'); doc.extra = extra; let lines = src.split(/\r?\n/).map((s, i) => [i + 1, s.trim()]);
  if (lines.find(l => l[1])?.[1] == '---') { const a = lines.findIndex(l => l[1] == '---'), b = lines.findIndex((l, i) => i > a && l[1] == '---'); for (const [, s] of lines.slice(a, b)) { const m = s.match(/^title:\s*(.+)$/); if (m) doc.title = unq(m[1].replace(/^'|'$/g, '')); } lines = lines.slice(b + 1); }
  let kind = null, seq = false; const out = [];
  for (const [n, s] of lines) {
    if (!s) continue;
    if (/^%%\{/.test(s)) continue; if (/^%%/.test(s) || START.test(s)) { out.push([n, s]); continue; }
    if (!kind) { const m = s.match(MERMAID); if (!m) { doc.warn(n, s, 'a Mermaid diagram starts with a word such as flowchart, sequenceDiagram or C4Container'); continue; } kind = m[1]; const d = s.slice(m[0].length).trim().match(/^(TB|TD|BT|RL|LR)\b/); if (d) doc.hint = /T|B/.test(d[1]) ? 'DOWN' : 'RIGHT'; const rest = s.slice(m[0].length).replace(/^\s*(TB|TD|BT|RL|LR)\b/, '').replace(/^\s*;\s*/, '').trim(); if (rest) out.push([n, rest]); continue; }
    out.push([n, s]);
  }
  const base = (kind || '').replace(/-beta|-v2|-elk/, '');
  if (!/^(graph|flowchart|sequenceDiagram|C4\w+|architecture)$/.test(base)) { doc.unsupported = base || 'unknown'; return doc; }
  if (base == 'sequenceDiagram') { seq = true; seqDoc(doc); }
  let hold = null;
  for (let [line, s] of out) {
    let m;
    if (/^%%/.test(s) || START.test(s)) { order(doc, s, line); continue; }
    if ((m = s.match(/^click\s+(\S+)\s+(.+)$/)) && !seq) { for (const q of m[2].matchAll(/"([^"]+)"/g)) doc.orders.push({ line, key: 'info', rest: `${m[1]} ${q[1]}`, text: s }); continue; }
    if ((m = s.match(/^title:?\s+(.+)$/)) && base != 'graph') { doc.title ||= tidy(m[1]); continue; }
    if (/^acc(Title|Descr)\b/.test(s)) { continue; }
    if (seq) { if (!seqMermaid(doc, s.replace(/;$/, ''), line)) doc.warn(line, s, 'this line was not understood and was skipped'); continue; }
    if (/^C4/.test(base)) {
      if (hold) { s = hold.s + ' ' + s; line = hold.line; hold = null; } const plain = s.replace(/"[^"]*"/g, ''); if (/^\w+\s*\(/.test(plain) && (plain.match(/\(/g) || []).length > (plain.match(/\)/g) || []).length) { hold = { s, line }; continue; }
      if (/^\}/.test(s)) { doc.close(); continue; } if (s == '{') { const g = [...doc.groups.values()].at(-1); if (g) doc.open(g); continue; }
      m = s.match(/^(\w+)\s*\(([\s\S]*)\)\s*(\{)?\s*$/); if (m && c4(doc, m[1], m[2], !!m[3], line)) continue;
      doc.warn(line, s, 'this line was not understood and was skipped'); continue;
    }
    if (base == 'architecture') { if (!archMermaid(doc, s, line)) doc.warn(line, s, 'this line was not understood and was skipped'); continue; }
    for (const part of splitOutside(s, ';')) if (part.trim() && !flowMermaid(doc, part.trim(), line)) doc.warn(line, part, 'this line was not understood and was skipped');
  }
  return finish(doc);
}
const splitOutside = (s, ch) => { const out = ['']; let q = false, d = 0; for (const c of s) { if (c == '"') q = !q; if (!q) { if ('[({'.includes(c)) d++; if ('])}'.includes(c)) d--; } if (c == ch && !q && d <= 0) out.push(''); else out[out.length - 1] += c; } return out; };

const SHAPE = [['(((', ')))', 'start'], ['((', '))', 'circle'], ['([', '])', 'round'], ['[(', ')]', 'database'], ['[[', ']]', 'rect'], ['[/', '/]', 'rect'], ['[/', '\\]', 'rect'], ['[\\', '\\]', 'rect'], ['[\\', '/]', 'rect'], ['{{', '}}', 'hexagon'], ['[', ']', 'rect'], ['(', ')', 'round'], ['{', '}', 'decision'], ['>', ']', 'rect']];
const NEWSHAPE = { cyl: 'database', cylinder: 'database', db: 'database', database: 'database', 'lin-cyl': 'disk', das: 'queue', 'h-cyl': 'queue', doc: 'document', docs: 'documents', document: 'document', diam: 'decision', decision: 'decision', diamond: 'decision', question: 'decision', circle: 'circle', circ: 'circle', 'sm-circ': 'start', start: 'start', stop: 'start', 'fr-circ': 'start', cloud: 'cloud', bolt: 'function', 'notch-rect': 'document', 'win-pane': 'disk', person: 'person' };
function flowNode(doc, s) {
  // returns how many characters were read
  const m = s.match(/^\s*([\p{L}\p{N}_][\p{L}\p{N}_.]*(?:-(?![-.>=])[\p{L}\p{N}_.]+)*)/u); if (!m) return null; const id = m[1]; let n = m[0].length, r = s.slice(n), k;
  if ((k = r.match(/^@\{([^}]*)\}/))) { const get = w => unq(k[1].match(re(`(?:^|[,\\s])${w}\\s*:\\s*("[^"]*"|[^,]+)`))?.[1] || ''); const hints = [], sh = NEWSHAPE[get('shape')], ic = get('icon'); if (ic) hints.push(ic.replace(/^.*[:/]/, '').replace(/^fa-/, '').replace(/-/g, ' ')); if (sh && !['database', 'queue', 'decision', 'circle', 'start', 'person', 'cloud'].includes(sh)) hints.push(sh); doc.node(id, { ...split(tidy(get('label') || id, hints)), shape: hints.includes(sh) ? 'rect' : sh || 'rect', hints }); n += k[0].length; r = s.slice(n); }
  else for (const [o, c, shape] of SHAPE) {
    if (!r.startsWith(o)) continue; let e; const q = r.slice(o.length).match(/^\s*"([\s\S]*?)"\s*/);
    if (q && r.startsWith(c, o.length + q[0].length)) e = o.length + q[0].length; else if (!q) e = r.indexOf(c, o.length); else continue; if (e < 0) continue;
    const txt = q ? q[1] : r.slice(o.length, e); if (!q && /[\[\]{}]/.test(txt) && o == '[') { const z = r.lastIndexOf(']'); if (z > e && !/--|==|-\./.test(r.slice(e, z))) e = z; }
    const hints = []; doc.node(id, { ...split(tidy(q ? q[1] : r.slice(o.length, e), hints)), shape, hints }); n += e + c.length; r = s.slice(n); break;
  }
  if (!doc.nodes.has(id) && !doc.groups.has(id)) doc.node(id, { shape: 'rect' });
  if ((k = r.match(/^:::([\w-]+)/))) { n += k[0].length; const g = doc.nodes.get(id); if (g) g.hints.push(k[1].replace(/[-_]/g, ' ')); }
  return { id, n };
}
const LINK = /^\s*(<|x(?=[-=])|o(?=[-=]))?(?:(--+|==+|-\.+-?)\s*(?:"([^"]*)"|([^\s|>\-=.][^|]*?))\s*(--+|==+|\.+-)([>xo])?|(--+|==+|-\.+-|~~~+)([>xo](?=[\s|\p{L}"]|$))?)\s*(?:\|\s*("[^"]*"|[^|]*)\s*\|)?\s*/u;
function flowMermaid(doc, s, line) {
  let m;
  if (/^(classDef|class|style|linkStyle|click|direction)\b/.test(s)) { if ((m = s.match(/^class\s+(\S+)\s+(\S+)/))) for (const i of m[1].split(',')) doc.nodes.get(i)?.hints.push(m[2].replace(/[-_]/g, ' ')); return true; }
  if ((m = s.match(/^subgraph\b\s*(.*)$/))) { const r = m[1].trim(), hints = [], x = r.match(/^([^\s\["]+)\s*\[\s*("?)([\s\S]*?)\2\s*\]$/); const id = x ? x[1] : unq(r) || `group${doc.groups.size + 1}`, p = split(tidy(x ? x[3] : r || ' ', hints)); doc.open(doc.group(id, { ...p, shape: 'boundary', hints })); return true; }
  if (/^end$/.test(s)) { doc.close(); return true; }
  const read = () => { const ids = []; for (; ;) { const n = flowNode(doc, s); if (!n) return ids.length ? ids : null; ids.push(n.id); s = s.slice(n.n); const a = s.match(/^\s*&\s*/); if (!a) return ids; s = s.slice(a[0].length); } };
  let from = read(); if (!from) return false; let ok = true;
  while (s.trim()) {
    s = s.replace(/^\s*[\w-]+@(?=[-=<])/, ''); m = s.match(LINK); if (!m) { ok = false; break; } const rest = s.slice(m[0].length), body = m[2] || m[7] || ''; s = rest; const to = read(); if (!to) { ok = false; break; }
    const label = tidy(m[3] ?? m[4] ?? m[9] ?? '').replace(/\n/g, ' '); if (!/^~/.test(body)) for (const f of from) for (const t of to) doc.edge({ from: f, to: t, label, dashed: /\./.test(body), both: !!m[1] && !!(m[6] || m[8]), line }); from = to;
  }
  return ok;
}
const ARCHICON = { cloud: 'cloud', database: 'database', disk: 'disk', internet: 'internet', server: 'server' };
function archMermaid(doc, s, line) {
  let m;
  if ((m = s.match(/^(group|service)\s+([\w-]+)\s*(?:\(([^)]*)\))?\s*(?:\[([^\]]*)\])?\s*(?:in\s+([\w-]+))?$/))) { const ic = (m[3] || '').replace(/^.*:/, '').replace(/^(aws|azure|gcp)-/, '').replace(/-/g, ' '); const o = { label: tidy(m[4] || m[2]), parent: m[5] || null }; if (m[1] == 'group') { doc.group(m[2], { ...o, shape: 'boundary', hints: ic ? [ic] : [] }); } else { const n = doc.node(m[2], { label: o.label, shape: ARCHICON[ic] == 'database' ? 'database' : '', iconHint: ic }); n.parent = o.parent; if (ic && ic != 'database' && ic != 'server') n.hints.push(ic); else if (ic == 'server') n.shape = 'node'; } return true; }
  if ((m = s.match(/^junction\s+([\w-]+)\s*(?:in\s+([\w-]+))?$/))) { const n = doc.node(m[1], { label: ' ', shape: 'junction' }); n.parent = m[2] || null; return true; }
  if ((m = s.match(/^([\w-]+)(?:\{group\})?\s*:\s*[TBLR]\s*(<)?--(?:\[([^\]]*)\]--?|\((.*?)\)--)?(>)?\s*[TBLR]\s*:\s*([\w-]+)/))) { const back = m[2] && !m[5]; doc.edge({ from: back ? m[6] : m[1], to: back ? m[1] : m[6], label: tidy(m[3] || m[4] || ''), both: !!(m[2] && m[5]), line }); return true; }
  return false;
}
function seqMermaid(doc, s, line) {
  let m; const S = doc.steps; const get = id => { doc.part(id, doc.nodes.has(id) ? {} : { ...split(tidy(id)), shape: 'participant' }); return id; };
  if ((m = s.match(/^(create\s+)?(participant|actor)\s+(.+?)(?:\s+as\s+(.+))?$/))) { const x = m[3].match(/^([^@\s]+)@\{(.*)\}$/), id = (x ? x[1] : m[3]).trim(), hints = []; const ty = x?.[2].match(/"?type"?\s*:\s*"?(\w+)/)?.[1]; doc.part(id, { ...split(tidy(m[4] || id, hints)), shape: m[2] == 'actor' ? 'actor' : { database: 'database', queue: 'queue', collections: 'collections', actor: 'actor' }[ty] || 'participant', hints, box: doc.box }); return true; }
  if ((m = s.match(/^box\b\s*(.*)$/))) { doc.box = doc.boxes.push({ label: tidy(m[1].replace(/^(rgba?\([^)]*\)|transparent|#\w+|(?:aqua|blue|red|green|purple|gray|grey|yellow|orange|pink|light\w+|dark\w+)(?=\s|$))\s*/i, '')) }) - 1; doc.inBox = true; return true; }
  if (/^end$/.test(s)) { if (doc.inBox) { doc.box = undefined; doc.inBox = false; } else if (doc.rects?.pop()) { } else S.push({ t: 'close' }); return true; }
  if (/^rect\b/.test(s)) { (doc.rects ??= []).push(true); return true; }
  if (/^autonumber/.test(s)) { doc.numbered = true; return true; } if (/^(link|links|properties|details)\b/.test(s)) return true;
  if ((m = s.match(/^(activate|deactivate|destroy)\s+(.+)$/))) { S.push({ t: m[1][0] == 'a' ? 'on' : 'off', id: m[2].trim() }); return true; }
  if ((m = s.match(/^(alt|opt|loop|par|critical|break)\b\s*(.*)$/))) { doc.rects?.push(false); S.push({ t: 'open', kind: m[1], label: tidy(m[2]) }); return true; }
  if ((m = s.match(/^(else|and|option)\b\s*(.*)$/))) { S.push({ t: 'else', label: tidy(m[2]) }); return true; }
  if ((m = s.match(/^note\s+(?:left of|right of|over)\s+([^:]+):\s*(.*)$/i))) { S.push({ t: 'note', over: m[1].split(',').map(x => get(x.trim())), label: tidy(m[2]) }); return true; }
  if ((m = s.match(/^(.+?)\s*(<<-?->>|-?->>|-?->|-?-[x)])\s*([+-])?\s*([^:]+?)\s*(?::\s*(.*))?$/))) { const [, a, ar, act, b, t] = m; get(a.trim()); get(b.trim()); S.push({ t: 'msg', from: a.trim(), to: b.trim(), label: tidy(t || '').replace(/\n/g, ' '), dashed: ar.replace('<<', '').startsWith('--'), async: ar.endsWith(')'), lost: ar.endsWith('x'), both: ar.startsWith('<<'), line }); if (act == '+') S.push({ t: 'on', id: b.trim() }); if (act == '-') S.push({ t: 'off', id: a.trim() }); return true; }
  return false;
}

// =================================================================== last touches
function finish(doc) {
  for (const x of doc.extra || []) order(doc, x, 0);
  const find = x => { if (doc.nodes.has(x) || doc.groups.has(x)) return x; const l = x.toLowerCase(); for (const n of [...doc.nodes.values(), ...doc.groups.values()]) if (n.id.toLowerCase() == l || n.label.toLowerCase() == l) return n.id; return null; };
  const known = () => [...doc.nodes.keys()].slice(0, 14).join(', ');
  if (doc.kind == 'arch') {
    for (const e of doc.edges) for (const k of ['from', 'to']) { const id = find(e[k]); if (id) e[k] = id; else { doc.warn(e.line, `${e.from} → ${e.to}`, `“${e[k]}” is not declared, so a plain element was added`); doc.stack = []; doc.node(e[k], { label: e[k], shape: '' }); } }
    // a frame with nothing inside is an ordinary element
    for (; ;) { const used = new Set([...doc.nodes.values(), ...doc.groups.values()].map(n => n.parent)); const empty = [...doc.groups.values()].filter(g => !used.has(g.id)); if (!empty.length) break; for (const g of empty) { doc.groups.delete(g.id); const { isGroup, ...n } = g; doc.nodes.set(g.id, { ext: false, ...n, shape: n.shape == 'boundary' ? '' : n.shape }); } }
    // anonymous frames only change the layout
    for (const n of doc.nodes.values()) if (!n.label) n.label = n.id;
    doc.edges = doc.edges.filter(e => { const up = (a, b) => { for (let p = b; p; p = doc.groups.get(p)?.parent) if (p == a) return true; }; const ok = e.from != e.to && !up(e.from, e.to) && !up(e.to, e.from); if (!ok) doc.warnings.push({ line: e.line || 0, text: `${e.from} -> ${e.to}`, why: e.from == e.to ? 'a line from an element to itself is not drawn' : 'a line between a group and something inside it is not drawn' }); return ok; });
  } else {
    // “return” answers the last call to the element that is active
    const stack = [], last = {}, out = [];
    for (const s of doc.steps) {
      if (s.t == 'msg' && s.to) last[s.to] = s.from; if (s.t == 'on') stack.push(s.id); if (s.t == 'off') { const i = stack.lastIndexOf(s.id); if (i >= 0) stack.splice(i, 1); }
      if (s.t == 'return') { const id = stack.pop(); if (id) { out.push({ t: 'msg', from: id, to: last[id] ?? null, label: s.label, dashed: true }, { t: 'off', id }); } continue; }
      out.push(s);
    }
    doc.steps = out;
  }
  applyOrders(doc, known);
  for (const f of doc.flows) f.path = f.path.map(p => { const id = find(p); if (!id) doc.warn(f.line, `@flow … ${p}`, `there is no element “${p}”. Elements: ${known()}`); return id; }).filter(Boolean);
  doc.flows = doc.flows.filter(f => f.path.length > 1);
  return doc;
}

// Finds the diagrams in a text: a .puml or .mmd file, or a Markdown page with ```mermaid and ```plantuml blocks
export function extract(text) {
  const out = []; let m; const at = i => text.slice(0, i).split('\n').length;
  const fence = /^[ \t]*(```+|~~~+)[ \t]*(mermaid|plantuml|puml|uml)\b[^\n]*\n([\s\S]*?)^[ \t]*\1[ \t]*$/gmi; while ((m = fence.exec(text))) out.push({ lang: /mermaid/i.test(m[2]) ? 'mermaid' : 'puml', src: m[3], line: at(m.index) });
  if (out.length) return out;
  const uml = /^[ \t]*@start\w+[\s\S]*?^[ \t]*@end\w+[ \t]*$/gm; while ((m = uml.exec(text))) out.push({ lang: 'puml', src: m[0], line: at(m.index) - 1, name: m[0].match(/^\s*@start\w+[ \t]+([^\n]+)/)?.[1]?.trim() });
  if (out.length) return out;
  const first = text.replace(/^\s*---\n[\s\S]*?\n---\s*\n/, '').split('\n').map(s => s.trim()).find(s => s && !/^%%/.test(s)) || '';
  return [{ lang: MERMAID.test(first) ? 'mermaid' : 'puml', src: text, line: 0 }];
}
export function parse(part, opts) { const doc = part.lang == 'mermaid' ? parseMermaid(part.src, opts) : parsePuml(part.src, opts); if (part.line) for (const w of doc.warnings) w.line += part.line; return doc; }
