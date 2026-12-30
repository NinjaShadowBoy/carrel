// Packs Alera (web/alera) into one self-contained page, public/alera/frame.html.
// AleraFigure.vue shows it in a sandboxed frame and sends it the diagram text.
import { mkdirSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
// @ts-expect-error Alera is plain JavaScript, kept as copied
import { core, elkSource, engine, read } from '../alera/src/build.js'

const web = dirname(dirname(fileURLToPath(import.meta.url)))
const out = join(web, 'public', 'alera', 'frame.html')

// Runs inside the frame. Only the embedding page may ask for a drawing.
const bridge = `
let view, turn = 0;
const host = document.getElementById('view');
const say = (type, message) => parent.postMessage({ type, message }, '*');
addEventListener('message', async e => {
  if (e.source !== parent || e.data?.type !== 'alera:draw') return;
  const me = ++turn, { source, dark } = e.data;
  try {
    const r = await Core.compile(Core.extract(source)[0], { LOGOS, ELK, include: () => null });
    if (me !== turn) return;
    if (r.error) throw new Error([r.error, ...r.warnings.map(w => w.why)].join(' '));
    view?.destroy();
    document.documentElement.dataset.theme = dark ? 'dark' : 'light';
    view = Alera.mount(host, r.ir, { dark });
    say('alera:drawn');
  } catch (error) {
    if (me === turn) say('alera:error', String(error.message || error).slice(0, 300));
  }
});
say('alera:ready');
`

// No network at all: everything the page needs is inline.
const policy = "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data: blob:; font-src data:"
const logos = JSON.stringify(JSON.parse(read('vendor/logos.json'))).replace(/</g, '\\u003c')

mkdirSync(dirname(out), { recursive: true })
writeFileSync(out, `<!DOCTYPE html>
<html>
<head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="${policy}">
<meta name="viewport" content="width=device-width,initial-scale=1"><title>Diagram</title>
<style>${read('vendor/figtree.css')}${read('src/view.css')}</style></head>
<body><main id="view"></main>
<script>${engine()}</script>
<script>${elkSource()}</script>
<script>${core()}</script>
<script>const LOGOS=${logos};${bridge}</script>
</body></html>
`)
console.log('Alera frame written to public/alera/frame.html')
