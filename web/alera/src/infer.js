import { CATALOG } from './catalog.js';

// Chooses a model and a logo for each element, from its shape, its name and its technology.
export const norm = s => (s || '').replace(/([a-zà-ÿ0-9])([A-Z])/g, '$1 $2').toLowerCase().normalize('NFD').replace(/[\u0300-\u036f]/g, '')
  .replace(/[’]/g, "'").replace(/[^a-z0-9.+#']+/g, ' ').replace(/\.(?=\s|$)/g, '').trim();
const WORDS = [];
for (const id in CATALOG) for (const a in CATALOG[id].alias) WORDS.push({ id, a: norm(a), k: CATALOG[id].alias[a] });
const PEOPLE = new Set(Object.values(CATALOG).filter(c => c.cat == 'people').map(c => c.id));
const inCat = (...k) => Object.values(CATALOG).filter(c => k.includes(c.cat)).map(c => c.id);
// What a drawn shape is allowed to become. Without an entry, any model but a person.
const LIMITS = {
  person: [...PEOPLE, 'agent', 'shop', 'bank', 'building'],
  database: [...inCat('data'), 'logs', 'registry', 'vault'],
  queue: [...inCat('messaging'), 'worker'],
  usecase: ['usecase'], decision: ['decision'], start: ['start'], interface: ['interface'], note: ['note'], junction: ['junction'],
};
export const SHAPES = {
  actor: 'person', person: 'person', agent: null, artifact: 'document', boundary: 'interface', card: null, circle: 'interface', cloud: 'cloud',
  collections: 'microservices', component: null, control: 'worker', database: 'database', entity: 'document', file: 'document', folder: 'files', frame: null,
  hexagon: null, interface: 'interface', label: 'note', node: 'server', package: null, process: null, queue: 'queue', rectangle: null, stack: 'microservices',
  storage: 'database', usecase: 'usecase', action: null, participant: null, system: null, container: null,
};
const has = (text, word) => {
  let i = -1;
  while ((i = text.indexOf(word, i + 1)) >= 0) {
    const end = i + word.length;
    if ((i == 0 || text[i - 1] == ' ') && (end == text.length || text[end] == ' ' || (text[end] == 's' && (end + 1 == text.length || text[end + 1] == ' ')))) return end;
  }
  return 0;
};
function best(raw, allowed) {
  // “OrderService” is read as two words, “PostgreSQL” as one
  const a = bestOf(norm(raw), allowed), b = /[a-z][A-Z]/.test(raw || '') ? bestOf(norm(raw.toLowerCase()), allowed) : null;
  return !a || (b && b.s > a.s) ? b : a;
}
function bestOf(text, allowed) {
  if (!text) return null;
  let top = null;
  for (const w of WORDS) {
    if (allowed && !allowed.has(w.id)) continue;
    const end = has(text, w.a); if (!end) continue;
    const whole = w.a.length >= text.length - 1;
    const s = w.k + (end >= text.length - 1 ? 1 : 0) + w.a.split(' ').length * .6 + w.a.length * .01 + (whole ? 3 : 0);
    if (!top || s > top.s) top = { id: w.id, s, word: w.a, whole };
  }
  return top;
}
export const findModel = name => {
  const n = norm(name); for (const id in CATALOG) if (id == name || norm(id) == n) return id;
  const b = best(n); return b && b.whole ? b.id : null;
};
export const suggest = text => {
  const seen = new Map(), n = norm(text);
  for (const w of WORDS) if (has(n, w.a) || w.a.includes(n) || n.split(' ').some(p => p.length > 3 && w.a.includes(p))) seen.set(w.id, Math.max(seen.get(w.id) || 0, w.k + (w.a == n ? 9 : 0)));
  return [...seen].sort((a, b) => b[1] - a[1]).map(x => x[0]);
};

export function chooseModel(n) {
  if (n.model) { const id = findModel(n.model); if (id) return { id, why: 'you chose it' }; n.badModel = n.model; }
  const shape = n.shape || '';
  const person = shape == 'person' || shape == 'actor';
  if (person) { const p = best(n.label, PEOPLE); if (p) return { id: p.id, why: `“${p.word}”` }; }
  let weak = null; // a plain “server” or “cloud” icon says less than the name
  for (const h of n.hints || []) { const id = findModel(h); if (id && !(person && !PEOPLE.has(id))) { if (['server', 'service', 'cloud', 'desktop', 'user', 'users', 'document', 'component', 'external', 'internet', 'step', 'node'].includes(id)) weak ||= { id, why: `“${h}”` }; else return { id, why: `“${h}”` }; } }
  const limit = LIMITS[shape == 'actor' ? 'person' : shape];
  if (limit?.length == 1) return { id: limit[0], why: 'its shape' };
  const all = new Set(limit || Object.keys(CATALOG).filter(i => !PEOPLE.has(i)));
  const L = best(n.label, all), K = best(n.tech, all);
  // a bare box called “User” or “Customers” is a person
  if (!limit && !n.tech && ['', 'round', 'rect', 'rectangle', 'circle', 'participant', 'system'].includes(shape)) { const p = best(n.label, PEOPLE); if (p?.whole) return { id: p.id, why: `“${p.word}”` }; }
  let b = L; if (K && (!L || K.s * .82 > L.s)) b = K;
  const soft = b && CATALOG[b.id].alias && b.s < 3 && !b.whole;
  if (shape == 'actor') { const g = best(n.label, new Set(Object.keys(CATALOG))); if (g && g.s > 5 && !PEOPLE.has(g.id)) return { id: g.id, why: `“${g.word}”` }; }
  if (b && !soft) return { id: b.id, why: `“${b.word}”` };
  if (weak) return weak;
  { const d = n.desc && n.desc.split(/\s+/).length < 5 && best(n.desc, all); if (d?.whole) return { id: d.id, why: `“${d.word}”` }; }
  if (n.ext) return { id: shape == 'person' ? 'user' : b && b.id != 'service' ? b.id : 'external', why: 'outside the system' };
  const d = SHAPES[shape];
  if (shape == 'actor' || shape == 'person') return { id: 'user', why: 'a person' };
  if (d && CATALOG[d]) return { id: d, why: 'its shape' };
  if (b) return { id: b.id, why: `“${b.word}”` };
  return { id: shape == 'component' ? 'component' : 'service', why: 'nothing more precise', unsure: true };
}

const VAGUE = new Set('go express square signal meta unity spring temporal apple phoenix astro bun flask swift teams expo ionic rust ruby java php scala consul vault prisma argo helm render railway notion resend zoom caddy kong steam sap git x envoy dbt safari chrome windows sanity'.split(' '));
const BROAD = new Set(['aws', 'amazon', 'azure', 'gcp', 'google', 'google cloud', 'microsoft azure', 'amazon web services', 'apple', 'linux', 'windows', 'meta']);
export function chooseLogo(n, LOGOS) {
  if (n.logo) { if (/^(none|no|off)$/i.test(n.logo)) return null; const w = norm(n.logo); for (const s in LOGOS) if (s == w || norm(LOGOS[s].t) == w || LOGOS[s].a.some(a => norm(a) == w)) return s; n.badLogo = n.logo; }
  let top = null; const label = norm((n.label || '').toLowerCase()), tech = norm((n.tech || '').toLowerCase()), hint = norm((n.hints || []).join(' ').toLowerCase());
  for (const s in LOGOS) for (const raw of LOGOS[s].a) {
    const a = norm(raw); let where = has(tech, a) ? 2 : has(hint, a) ? 1.5 : has(label, a) ? 1 : 0;
    if (!where || (where == 1 && VAGUE.has(a) && label != a)) continue;
    const score = a.length + (BROAD.has(a) ? -20 : 0) - (where == 2 ? tech.indexOf(a) * .3 : 0);
    if (!top || score > top.score) top = { s, score };
  }
  if (!top && n.desc) { const d = norm(n.desc.toLowerCase()); for (const s in LOGOS) if (LOGOS[s].a.some(a => norm(a) == d)) return s; }
  return top && top.s;
}

// What travels along a cable
export const payload = text => {
  const t = norm(text); const m = (...w) => w.some(x => has(t, x));
  if (m('pay', 'pays', 'payment', 'charge', 'refund', 'money', 'deposit', 'invoice', 'billing', 'checkout', 'fee', 'paiement', 'paie', 'paye')) return 'coin';
  if (m('email', 'mail', 'sms', 'message', 'messages', 'notification', 'notify', 'notifies', 'newsletter', 'reminder', 'invite', 'e mail', 'courriel')) return 'letter';
  if (m('file', 'document', 'photo', 'image', 'upload', 'report', 'pdf', 'csv', 'export', 'log', 'page', 'fichier', 'rapport', 'backup', 'asset', 'static')) return 'page';
  if (m('deploy', 'container', 'build', 'package', 'order', 'parcel', 'ship', 'job', 'task', 'event', 'publish', 'enqueue', 'artifact')) return 'cube';
  return 'ball';
};
