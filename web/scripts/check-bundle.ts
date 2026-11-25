// Bundle ratchet. Run with `bun run check:bundle` (also chained to `bun run build`).
import { existsSync, readFileSync, readdirSync, statSync, writeFileSync } from 'node:fs'
import { dirname, join, relative } from 'node:path'
import { fileURLToPath } from 'node:url'

const web = dirname(dirname(fileURLToPath(import.meta.url)))
const dist = join(web, 'dist')
const budgetPath = join(web, 'bundle-budget.json')
const update = process.argv.includes('--update')

interface Budget {
  entryJsGzip: number
  maxChunkGzip: number
  totalGzip: number
  heavy: string[]
}

const htmlPath = join(dist, 'index.html')
if (!existsSync(htmlPath)) {
  console.error('FAIL [bundle] web/dist/index.html is missing; run `bun run build` first')
  process.exit(1)
}

function walk(dir: string): string[] {
  const out: string[] = []
  for (const name of readdirSync(dir)) {
    const p = join(dir, name)
    if (statSync(p).isDirectory()) out.push(...walk(p))
    else if (/\.(js|css)$/.test(name)) out.push(p)
  }
  return out
}

const files = walk(dist).map((p) => {
  const buf = readFileSync(p)
  return {
    name: relative(dist, p).replaceAll('\\', '/'),
    raw: buf.byteLength,
    gzip: Bun.gzipSync(buf).byteLength,
    text: p.endsWith('.js') ? buf.toString('utf8') : '',
  }
})

// Brand logos and non-core Lucide icons are fetched lazily from /assets/*.json.
// A missed emit leaves a dangling reference that the SPA fallback answers with
// index.html, and every logo silently stays a blank square.
const collectionRefs = new Set<string>()
for (const file of walk(dist)) {
  if (!file.endsWith('.js')) continue
  for (const m of readFileSync(file, 'utf8').matchAll(/\/assets\/(?:lucide-all|simple-icons)-[0-9a-f]{8}\.json/g)) {
    collectionRefs.add(m[0]!)
  }
}

// Strip <template data-nuxt-prefetch> so only actual boot-loaded entry scripts,
// modulepreloads, and stylesheets are counted in the entry set.
const html = readFileSync(htmlPath, 'utf8').replace(/<template\s+data-nuxt-prefetch[\s\S]*?<\/template>/g, '')
const entryNames = new Set(
  [...html.matchAll(/(?:src|href)="\/?((?:assets|_nuxt)\/[^"]+\.(?:js|css))"/g)].map((m) => m[1]!),
)
const entry = files.filter((f) => entryNames.has(f.name))
const entryJs = entry.filter((f) => f.name.endsWith('.js'))
const sum = (list: typeof files, key: 'raw' | 'gzip') => list.reduce((n, f) => n + f[key], 0)
const metrics = {
  entryJsGzip: sum(entryJs, 'gzip'),
  maxChunkGzip: Math.max(0, ...files.map((f) => f.gzip)),
  totalGzip: sum(files, 'gzip'),
}

const heavyMarkers: Record<string, RegExp> = {
  vega: /vega-lite|VegaLite|["']vega["']/i,
  'vega-lite': /vega-lite|VegaLite/i,
  'smiles-drawer': /smiles-drawer|SmilesDrawer/i,
  wavedrom: /wavedrom|WaveDrom/i,
  'd3-geo': /d3-geo|geoMercator|geoNaturalEarth1/i,
  'world-atlas': /world-atlas|countries-110m/i,
  katex: /katex/i,
}
const heavyFound = new Map<string, string>()
for (const f of entryJs) {
  for (const [lib, marker] of Object.entries(heavyMarkers)) {
    if (marker.test(f.text) && !heavyFound.has(lib)) heavyFound.set(lib, f.name)
  }
}

const kib = (n: number) => `${(n / 1024).toFixed(1)} kB`
console.log(`BUNDLE entry JS: ${kib(metrics.entryJsGzip)} gzip over ${entryJs.length} files (raw ${kib(sum(entryJs, 'raw'))})`)
console.log(`BUNDLE biggest chunk: ${[...files].sort((a, b) => b.gzip - a.gzip)[0]?.name ?? '-'} ${kib(metrics.maxChunkGzip)} gzip`)
console.log(`BUNDLE total JS+CSS: ${kib(metrics.totalGzip)} gzip over ${files.length} files`)
for (const f of [...files].sort((a, b) => b.gzip - a.gzip).slice(0, 10)) {
  console.log(`BUNDLE top: ${kib(f.gzip).padStart(10)} gzip  ${kib(f.raw).padStart(10)} raw  ${f.name}`)
}
console.log(`BUNDLE heavy libs in entry: ${[...heavyFound].map(([lib, file]) => `${lib} (${file})`).join(', ') || 'none'}`)

let failed = false
if (!collectionRefs.size) {
  console.error('FAIL [bundle] the bundle references no icon collection asset')
  failed = true
}
for (const ref of collectionRefs) {
  if (existsSync(join(dist, ref))) continue
  console.error(`FAIL [bundle] ${ref} is missing; brand logos would never load`)
  failed = true
}
if (collectionRefs.size) console.log(`PASS [bundle] ${collectionRefs.size} icon collection assets present`)

if (update) {
  const next: Budget = {
    entryJsGzip: Math.ceil(metrics.entryJsGzip * 1.1),
    maxChunkGzip: Math.ceil(metrics.maxChunkGzip * 1.1),
    totalGzip: Math.ceil(metrics.totalGzip * 1.1),
    heavy: [...heavyFound.keys()].sort(),
  }
  writeFileSync(budgetPath, `${JSON.stringify(next, null, 2)}\n`)
  console.log(`UPDATED bundle-budget.json: ${JSON.stringify(next)}`)
} else if (existsSync(budgetPath)) {
  const budget = JSON.parse(readFileSync(budgetPath, 'utf8')) as Budget
  for (const key of ['entryJsGzip', 'maxChunkGzip', 'totalGzip'] as const) {
    const value = metrics[key]
    const limit = budget[key]
    const pct = Math.round((value / limit) * 100)
    if (value > limit) {
      console.error(`FAIL [bundle] ${key}: ${kib(value)} gzip exceeds budget ${kib(limit)} (${pct}%)`)
      failed = true
    } else {
      console.log(`PASS [bundle] ${key}: ${kib(value)} gzip (${pct}% of ${kib(limit)})`)
    }
  }
  for (const [lib] of heavyFound) {
    if (!budget.heavy.includes(lib)) {
      console.error(`FAIL [bundle] heavy lib ${lib} is in entry chunk`)
      failed = true
    }
  }
} else {
  for (const [lib] of heavyFound) {
    console.error(`FAIL [bundle] heavy lib ${lib} leaked into entry chunk`)
    failed = true
  }
}
process.exit(failed ? 1 : 0)
