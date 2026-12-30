// Puts the pieces into one page. Runs in Node only.
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
const HOME = path.join(path.dirname(fileURLToPath(import.meta.url)), '..');
export const read = f => fs.readFileSync(path.join(HOME, f), 'utf8');
const plain = f => read(`src/${f}.js`).replace(/^import .*$/gm, '').replace(/^export \{.*\};?$/gm, '').replace(/^export /gm, '');
const guard = s => s.replace(/<\/script/gi, '<\\/script');
export const engine = () => guard(read('vendor/three.js') + `\nconst Alera=(()=>{\n${['kit', 'models-a', 'models-b', 'stage', 'arch', 'seq', 'view'].map(plain).join('\n')}\nreturn{mount,gallery,M};\n})();`);
export const core = () => guard(`const Core=(()=>{\n${['catalog', 'look', 'infer', 'parse', 'layout', 'compile'].map(plain).join('\n')}\nreturn{CATALOG,CATEGORIES,COLORS,compile,extract,findModel,suggest};\n})();`);
export const elkSource = () => guard(read('vendor/elk.js'));
const esc = s => String(s).replace(/[&<>"]/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' })[c]);
export function page(ir, { still = false } = {}) {
  return `<!DOCTYPE html>
<html lang="en"${ir.theme ? ` data-theme="${ir.theme}"` : ''}>
<head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>${esc(ir.title || 'Diagram')}</title>
<style>${read('vendor/figtree.css')}${read('src/view.css')}</style></head>
<body><main id="view"></main>
<script>${engine()}</script>
<script>Alera.mount(document.getElementById('view'),${JSON.stringify(ir).replace(/</g, '\\u003c')},${JSON.stringify({ still })});</script>
</body></html>
`;
}

export function showcase(examples) {
  const logos = JSON.parse(read('vendor/logos.json')), n = plain('catalog').match(/^[a-z][a-z0-9-]*\|/gm).length;
  return `<!DOCTYPE html>
<html lang="en">
<head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>Models and diagrams · Alera</title>
<style>${read('vendor/figtree.css')}${read('src/view.css').replace(/^body\{.*$/m, '')}${read('src/showcase.css')}</style></head>
<body><header class="top"><strong>Alera</strong><nav role="tablist"><button role="tab" data-for="models">Models</button><button role="tab" data-for="diagrams">Diagrams</button></nav><div class="r"><button id="tone" type="button"></button></div></header>
<section id="models"><div class="find"><input id="q" type="search" placeholder="Search by keyword (${n} models, ${Object.keys(logos).length} logos)" aria-label="Search models and logos"></div><div class="cats"></div><div id="grid"></div><div id="logosec"><h2>Logos</h2><div class="logos" id="logos"></div></div><p class="none" id="none" hidden>No matches. Try another keyword or select All.</p></section>
<section id="diagrams" hidden><div class="src"><label for="ex">Example diagram</label><select id="ex"></select><label for="src">PlantUML or Mermaid source</label><textarea id="src" spellcheck="false" autocomplete="off"></textarea><details class="opt"><summary>Customize the diagram</summary><div id="opts"></div></details><div class="out" id="out" aria-live="polite"></div></div><div id="stage"></div></section>
<dialog></dialog>
<script>${engine()}</script><script>${elkSource()}</script><script>${core()}</script>
<script>const LOGOS=${JSON.stringify(logos)},EXAMPLES=${JSON.stringify(examples).replace(/</g, '\\u003c')};
${guard(read('src/showcase.js'))}</script>
</body></html>
`;
}
