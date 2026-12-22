// Generates dist/sw.js from pwa/sw.js after `nuxt generate` so paired phones
// precache the exact shell assets emitted into dist/.
import { selection } from './slices'
import { rmSync } from 'node:fs'
import { createHash } from 'node:crypto'
import { existsSync, readFileSync, readdirSync, statSync, writeFileSync } from 'node:fs'
import { dirname, join, relative } from 'node:path'
import { fileURLToPath } from 'node:url'

const web = dirname(dirname(fileURLToPath(import.meta.url)))
const { hex, names } = selection(process.env.CARREL_SLICES)
const dist = hex === selection().hex ? join(web, 'dist') : join(web, '.variants', hex, 'dist')
const templatePath = join(web, 'pwa', 'sw.js')

if (!existsSync(dist) || !existsSync(templatePath)) {
  console.error('FAIL [sw] dist/ or pwa/sw.js is missing')
  process.exit(1)
}

const files = new Set<string>(['./'])
function walk(dir: string) {
  for (const name of readdirSync(dir)) {
    if (name.startsWith('.') || name === 'sw.js') continue
    const p = join(dir, name)
    if (statSync(p).isDirectory()) {
      walk(p)
      continue
    }
    const rel = relative(dist, p).replaceAll('\\', '/')
    if (
      rel === 'index.html' ||
      rel === '200.html' ||
      rel === '404.html' ||
      /\.(map|ttf|woff)$/.test(rel)
    ) {
      continue
    }
    files.add(rel)
  }
}

if (!names.includes('notebook')) rmSync(join(dist, 'icons/notebooklm.svg'), { force: true })
if (!names.includes('rewards')) rmSync(join(dist, 'study-window.svg'), { force: true })
writeFileSync(join(dist, 'slices.txt'), hex)
walk(dist)
const list = [...files].sort()
const template = readFileSync(templatePath, 'utf8')
const hash = createHash('sha256')
hash.update(template)
for (const rel of list) {
  hash.update('\0')
  hash.update(rel)
  const filePath = rel === './' ? join(dist, 'index.html') : join(dist, rel)
  if (existsSync(filePath) && statSync(filePath).isFile()) {
    hash.update('\0')
    hash.update(readFileSync(filePath))
  }
}
const version = hash.digest('hex').slice(0, 12)
const source = template
  .replace("'__VERSION__'", JSON.stringify(version))
  .replace('__PRECACHE__', JSON.stringify(list))

writeFileSync(join(dist, 'sw.js'), source)
console.log(`SW generated dist/sw.js (v=${version}, ${list.length} precached assets)`)
