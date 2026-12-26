// Redraws media/share/*.png, the pictures shown when a link to the page is
// shared, one per language. Needs a Chromium browser:
//   BROWSER=brave-browser bun site/share.ts
import { spawn } from 'node:child_process'
import { mkdtemp, rm } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { languages } from './build'

const site = Bun.serve({ port: 0, hostname: '127.0.0.1', async fetch(request) {
  const { pathname } = new URL(request.url)
  const file = Bun.file(join(import.meta.dir, 'dist', pathname.endsWith('/') ? `${pathname}index.html` : pathname))
  return await file.exists() ? new Response(file) : new Response(null, { status: 404 })
} })
const profile = await mkdtemp(join(tmpdir(), 'carrel-share-'))
const browser = spawn(process.env.BROWSER ?? 'chromium', ['--headless=new', '--remote-debugging-port=9517', `--user-data-dir=${profile}`, '--accept-lang=en', 'about:blank'], { stdio: 'ignore' })
let address: string | undefined
for (let tries = 0; !address && tries < 100; tries++) {
  await Bun.sleep(150)
  const tabs = await fetch('http://127.0.0.1:9517/json').then(r => r.json()).catch(() => []) as { type: string; webSocketDebuggerUrl: string }[]
  address = tabs.find(tab => tab.type === 'page')?.webSocketDebuggerUrl
}
if (!address) throw new Error('The browser did not start. Set BROWSER to a Chromium browser.')
const socket = new WebSocket(address)
await new Promise(ready => { socket.onopen = ready })
let calls = 0
const send = (method: string, params = {}) => new Promise<any>(done => {
  const id = ++calls
  const hear = (event: MessageEvent) => {
    const message = JSON.parse(event.data)
    if (message.id === id) { socket.removeEventListener('message', hear); done(message.result) }
  }
  socket.addEventListener('message', hear)
  socket.send(JSON.stringify({ id, method, params }))
})

// The top of the page itself, without what cannot be clicked in a picture.
const CSS = `.links,.lang,.quiet,main,footer{display:none!important}.hero{height:630px;padding:22px 60px 0!important;overflow:hidden}
.stage{grid-template-columns:510px 1fr;height:562px}.pitch{padding:0 0 30px}h1{font-size:58px!important}.lead{font-size:20px}.scene svg{margin-bottom:0}.scene .butler{bottom:6.5%}`
await send('Emulation.setDeviceMetricsOverride', { width: 1200, height: 630, deviceScaleFactor: 1, mobile: false })
for (const [code, { page }] of Object.entries(languages)) {
  await send('Page.navigate', { url: `${site.url}${code === 'en' ? '' : `${code}/`}` })
  await Bun.sleep(700)
  const free = page.heroNote.split(/(?<=[.。])/)[0]!.replace(/[.。]$/, '')
  await send('Runtime.evaluate', { awaitPromise: true, expression: `(async () => {
    document.head.append(Object.assign(document.createElement('style'), { textContent: ${JSON.stringify(CSS)} }))
    document.getElementById('get').textContent = ${JSON.stringify(free)}
    document.getElementById('get-note').textContent = 'carrel.alexabena.space'
    await document.fonts.ready
  })()` })
  await Bun.sleep(1500) // Butler finishes his bow and looks up
  const { data } = await send('Page.captureScreenshot')
  await Bun.write(join(import.meta.dir, `media/share/${code}.png`), Buffer.from(data, 'base64'))
}
await send('Browser.close').catch(() => {})
browser.kill()
await Bun.sleep(500)
await rm(profile, { recursive: true, force: true })
site.stop(true)
process.exit()
