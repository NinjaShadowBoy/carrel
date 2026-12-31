import { CATALOG, COLORS } from './catalog.js';
import { parse } from './parse.js';
import { chooseModel, chooseLogo, payload, findModel, suggest } from './infer.js';
import { isDark } from './look.js';
import { layoutArch } from './layout.js';

export const STATES = ['down', 'busy', 'off', 'new'];
const UNSUPPORTED = 'This kind of diagram has no 3D view. Use a component, deployment, use case, C4 or sequence diagram (PlantUML), or flowchart, C4, architecture-beta or sequenceDiagram (Mermaid).';

// Text of a diagram → everything the page needs to draw it. `report` says what each element became and why.
export async function compile(part, { LOGOS, include, extra } = {}) {
  const doc = parse(part, { include, extra }), report = [], warnings = doc.warnings;
  if (doc.unsupported) return { error: `“${doc.unsupported}”: ${UNSUPPORTED}`, warnings, report };
  if (!doc.nodes.size) return { error: 'No element was found in this diagram.', warnings, report };
  const used = {}, face = n => {
    const m = chooseModel(n), logo = chooseLogo(n, LOGOS); if (logo) used[logo] = { t: LOGOS[logo].t, c: LOGOS[logo].c, p: LOGOS[logo].p };
    if (n.badModel) warnings.push({ line: 0, text: `@model ${n.id} ${n.badModel}`, why: `there is no model “${n.badModel}”. Close to it: ${suggest(n.badModel).slice(0, 5).join(', ') || 'run the list command'}` });
    if (n.badLogo) warnings.push({ line: 0, text: `@logo ${n.id} ${n.badLogo}`, why: 'there is no such logo; the element is shown without one' });
    if (n.state && !STATES.includes(n.state)) { warnings.push({ line: 0, text: `@state ${n.id} ${n.state}`, why: `known states: ${STATES.join(', ')}` }); n.state = ''; }
    return { m, logo };
  };
  const nodes = [...doc.nodes.values()].map(n => {
    const { m, logo } = face(n); report.push({ id: n.id, label: n.label, model: m.id, why: m.why, unsure: !!m.unsure, logo });
    return { id: n.id, label: n.label.trim(), tech: n.tech || '', desc: n.desc || '', note: n.note || '', info: n.info || '', quiet: !!n.quiet, tint: !!n.tint, scale: n.scale || 1, model: m.id, color: n.tint || COLORS[CATALOG[m.id].color], logo: logo || '', state: n.state || '', ext: !!n.ext, parent: n.parent, order: n.order, box: n.box };
  });
  const ir = { kind: doc.kind, title: doc.title, theme: doc.theme, lang: doc.lang, nodes, logos: used, look: doc.look };
  if (doc.look.background) ir.theme ||= isDark(doc.look.background) ? 'dark' : 'light';
  if (typeof doc.look.play == 'string') { const f = doc.flows.find(f => f.name.toLowerCase() == doc.look.play.toLowerCase()); if (f) doc.look.play = f.name; else { warnings.push({ line: 0, text: `@play ${doc.look.play}`, why: `there is no @flow with this name${doc.flows.length ? '. Names: ' + doc.flows.map(f => f.name).join(', ') : ''}` }); doc.look.play = true; } }
  if (doc.kind == 'seq') {
    nodes.sort((a, b) => a.order - b.order); for (const n of nodes) { const c = CATALOG[n.model]; n.fit = +(Math.min(1, 1.55 / c.w, 1.4 / c.d) * Math.min(1.3, n.scale)).toFixed(2); } ir.steps = doc.steps.map(({ line, ...s }) => s.t == 'msg' ? { ...s, load: s.load || payload(s.label) } : s); ir.numbered = !!doc.numbered; ir.boxes = doc.boxes;
    if (!ir.steps.some(s => s.t == 'msg')) warnings.push({ line: 0, text: '', why: 'this sequence diagram has no message' });
  } else {
    ir.groups = [...doc.groups.values()].map(g => { const logo = chooseLogo({ ...g, label: g.label }, LOGOS); if (logo) used[logo] = { t: LOGOS[logo].t, c: LOGOS[logo].c, p: LOGOS[logo].p }; return { id: g.id, label: (g.label || '').trim(), tech: g.tech || '', desc: g.desc || '', info: g.info || '', note: g.note || '', quiet: !!g.quiet, tint: g.tint || '', parent: g.parent ?? null, logo: logo || '' }; });
    const byId = new Map(nodes.map(n => [n.id, n]));
    const turned = (e, t) => e.attach?.[t] || undefined;
    ir.edges = doc.edges.map(e => { const to = byId.get(e.to), load = e.load || payload(e.label), cat = to && CATALOG[to.model].cat; return { from: e.from, to: e.to, label: e.label, tech: e.tech || '', desc: e.desc || '', info: e.info || '', fromAt: turned(e, 0), toAt: turned(e, 1), dashed: e.dashed, both: e.both, load, tint: !!e.tint, color: e.tint || (load == 'coin' ? COLORS.gold : { data: COLORS.teal, messaging: COLORS.gold, ai: COLORS.violet, security: COLORS.gold, ops: COLORS.green }[cat] || COLORS.blue) }; });
    ir.flows = doc.flows.map(({ name, path }) => ({ name, path })); ir.hint = doc.hint; ir.direction = doc.direction; ir.spacing = doc.spacing; ir.arrange = doc.arrange; ir.curved = !!doc.curved;
    for (const f of ir.flows) for (let i = 1; i < f.path.length; i++) { const [a, b] = [f.path[i - 1], f.path[i]]; if (!ir.edges.some(e => (e.from == a && e.to == b) || (e.from == b && e.to == a))) warnings.push({ line: 0, text: `@flow ${f.name}`, why: `there is no line between “${a}” and “${b}”; the walk jumps there` }); }
    layoutArch(ir);
  }
  return { ir, warnings, report };
}
export { CATALOG, findModel, suggest };
