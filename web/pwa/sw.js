// Carrel service worker (paired phones only; src/lib/pwa.ts registers it).
// The build (vite.config.ts, carrelServiceWorker) fills in VERSION and
// PRECACHE. It keeps the app shell so the installed app opens when the PC
// is unreachable, and a copy of the study data for offline reading (below).
const VERSION = '__VERSION__'
const PRECACHE = __PRECACHE__
const CACHE = 'carrel-shell-' + VERSION
const INDEX = new URL('./', self.registration.scope).href
// A PC asleep behind Tailscale can leave a request hanging: past this, the
// cached shell answers (the network answer still refreshes the cache).
const NAV_TIMEOUT_MS = 4000

self.addEventListener('install', (event) => {
  event.waitUntil(
    caches
      .open(CACHE)
      .then((c) => c.addAll(PRECACHE.map((u) => new Request(new URL(u, self.registration.scope), { cache: 'reload' }))))
      .then(() => self.skipWaiting()),
  )
})

self.addEventListener('activate', (event) => {
  event.waitUntil(
    caches
      .keys()
      .then((keys) => Promise.all(keys.filter((k) => k.startsWith('carrel-shell-') && k !== CACHE).map((k) => caches.delete(k))))
      .then(() => self.clients.claim()),
  )
})

function fromNetworkThenCache(request) {
  const network = fetch(request).then(async (res) => {
    // 5xx: tailscale serve answers 502 when Carrel is not running.
    if (!res.ok) throw new Error('HTTP ' + res.status)
    const cache = await caches.open(CACHE)
    await cache.put(INDEX, res.clone())
    return res
  })
  network.catch(() => {}) // a late failure after the timeout is expected
  const timeout = new Promise((resolve) => setTimeout(resolve, NAV_TIMEOUT_MS))
  const cached = () => caches.match(INDEX)
  return Promise.race([network, timeout.then(cached)])
    .then((res) => res || network)
    .catch(async () => (await cached()) || Response.error())
}

async function fromCacheThenNetwork(request) {
  const hit = await caches.match(request)
  if (hit) return hit
  const res = await fetch(request)
  if (res.ok) {
    const cache = await caches.open(CACHE)
    await cache.put(request, res.clone())
  }
  return res
}

// ---------------------------------------------------------------- study data
// Offline reading: the study data a phone reads (course pages, lessons and
// their images, glossary, reference sheets) is kept in DATA, a cache that
// survives app updates. The PC's answer always wins and refreshes the copy;
// the copy answers only when the PC does not (offline, asleep). The phone
// also fills DATA itself when the learner keeps a course (stores/offline.ts).
const DATA = 'carrel-data'
const API_TIMEOUT_MS = 4000
const KEPT = [
  /^\/api\/app$/,
  /^\/api\/courses$/,
  /^\/api\/courses\/[^/]+$/,
  /^\/api\/courses\/[^/]+\/(glossary|reference|resources|records|offline|exam\/summary)$/,
  /^\/api\/courses\/[^/]+\/reference\/[^/]+$/,
  /^\/api\/courses\/[^/]+\/lessons\/[^/]+(\/asset)?$/,
]
const keptPath = (path) => KEPT.some((re) => re.test(path))

function offlineJSON(message) {
  return new Response(JSON.stringify({ error: message }), {
    status: 503,
    headers: { 'Content-Type': 'application/json; charset=utf-8', 'X-Carrel-Offline': '1' },
  })
}

// A saved copy, marked so the app can say it is offline.
async function savedCopy(request) {
  const hit = await caches.open(DATA).then((c) => c.match(request))
  if (!hit) return null
  const headers = new Headers(hit.headers)
  headers.set('X-Carrel-Offline', '1')
  return new Response(await hit.blob(), { status: hit.status, statusText: hit.statusText, headers })
}

function studyData(request) {
  const network = fetch(request).then(async (res) => {
    // Do not mask auth revocation (401/403) or missing resources (404) with cached copies;
    // throw on other non-OK statuses (e.g. Tailscale 502 when PC is off) so savedCopy answers.
    if (res.status === 401 || res.status === 403 || res.status === 404) return res
    if (!res.ok) throw new Error('HTTP ' + res.status)
    await caches.open(DATA).then((c) => c.put(request, res.clone()))
    return res
  })
  network.catch(() => {})
  const late = new Promise((resolve) => setTimeout(resolve, API_TIMEOUT_MS)).then(() => savedCopy(request))
  return Promise.race([network, late])
    .then((res) => res || network)
    .catch(async () => (await savedCopy(request)) || offlineJSON('Offline: this page is not saved on this phone. Keep the course on this phone while the PC is reachable.'))
}

// Everything else under /api goes to the PC; when it cannot be reached the
// app gets a clear message instead of "Failed to fetch".
function passThrough(request) {
  return fetch(request).catch(() =>
    offlineJSON(request.method === 'GET'
      ? 'Offline: this needs the PC. Reconnect to it and try again.'
      : 'Offline: changes need the PC. Reconnect to it and try again.'),
  )
}

self.addEventListener('fetch', (event) => {
  const req = event.request
  const url = new URL(req.url)
  if (url.origin !== self.location.origin) return
  if (url.pathname === '/api' || url.pathname.startsWith('/api/')) {
    if (url.pathname === '/api/events') return // live stream: the browser reconnects it
    event.respondWith(req.method === 'GET' && keptPath(url.pathname) ? studyData(req) : passThrough(req))
    return
  }
  if (req.method !== 'GET') return
  if (req.mode === 'navigate') {
    event.respondWith(fromNetworkThenCache(req))
    return
  }
  event.respondWith(fromCacheThenNetwork(req))
})
