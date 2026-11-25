// Frontend structure ratchet for Nuxt 4 app/ directory.
import { existsSync, readFileSync, readdirSync, writeFileSync } from 'node:fs'
import { dirname, join, relative } from 'node:path'
import { fileURLToPath } from 'node:url'

const web = dirname(dirname(fileURLToPath(import.meta.url)))
const appDir = join(web, 'app')
const baselinePath = join(web, 'structure-baseline.json')
const update = process.argv.includes('--update')

interface Baseline {
  longFiles: Record<string, number>
  props: Record<string, number>
  any: Record<string, number>
  deepImports: Record<string, number>
  consoleLog: string[]
  vhtml: string[]
}

function walk(dir: string): string[] {
  const out: string[] = []
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const p = join(dir, entry.name)
    if (entry.isDirectory()) out.push(...walk(p))
    else if (/\.(vue|ts)$/.test(entry.name)) out.push(p)
  }
  return out
}

function countProps(text: string): number {
  const m = text.match(/defineProps\s*<\{([\s\S]*?)\}>\s*\(|defineProps\s*\(\s*\{([\s\S]*?)\}\s*\)/)
  const body = m?.[1] ?? m?.[2] ?? ''
  const lines = (body.match(/^\s*\w+\??\s*:/gm) ?? []).length
  return lines || (body.match(/\b\w+\??\s*:/g) ?? []).length
}

const results = {
  longFiles: {} as Record<string, number>,
  props: {} as Record<string, number>,
  any: {} as Record<string, number>,
  deepImports: {} as Record<string, number>,
  consoleLog: [] as string[],
  vhtml: [] as string[],
}
const safeVHtml = /renderInline|renderMarkdown|\bmd\(|sanitize|safeSvg|hydrated|scopedSvg|qrSvg|appQr|out\.html|inline\(/

for (const p of walk(appDir)) {
  const name = relative(web, p).replaceAll('\\', '/')
  const text = readFileSync(p, 'utf8')
  const lines = text.split(/\r?\n/).length
  if (lines > 600) results.longFiles[name] = lines
  const props = countProps(text)
  if (props > 12) results.props[name] = props
  const anys = (text.match(/:\s*any\b|\bas\s+any\b|\bany\[\]|<any>|,\s*any\s*>/g) ?? []).length
  if (anys > 0) results.any[name] = anys
  const deep = (text.match(/(?:from|import\()\s*['"]\.\.[/\\]\.\.[/\\]\.\./g) ?? []).length
  if (deep > 0) results.deepImports[name] = deep
  if (/\bconsole\.log\s*\(/.test(text)) results.consoleLog.push(name)
  for (const line of text.split(/\r?\n/)) {
    const m = line.match(/v-html="([^"]*)"/)
    if (!m) continue
    const hasSanitizer = /DOMPurify|sanitize/i.test(text)
    if (!hasSanitizer && !safeVHtml.test(m[1]!) && !results.vhtml.includes(name)) results.vhtml.push(name)
  }
}

let failed = false
const warn = (msg: string) => console.log(`WARN [structure] ${msg}`)
const fail = (msg: string) => {
  console.error(`FAIL [structure] ${msg}`)
  failed = true
}

if (update) {
  writeFileSync(baselinePath, `${JSON.stringify(results, null, 2)}\n`)
  console.log(`UPDATED structure-baseline.json: ${JSON.stringify({
    files: Object.keys(results.longFiles).length,
    props: Object.keys(results.props).length,
    any: Object.keys(results.any).length,
    deepImports: Object.keys(results.deepImports).length,
    consoleLog: results.consoleLog.length,
    vhtml: results.vhtml.length,
  })}`)
} else {
  if (results.vhtml.length) {
    for (const name of results.vhtml) fail(`${name} has unsanitized v-html`)
  }
  if (results.consoleLog.length) {
    for (const name of results.consoleLog) fail(`${name} contains console.log`)
  }
  for (const [name, lines] of Object.entries(results.longFiles)) warn(`${name} is ${lines} lines (> 600)`)
  for (const [name, props] of Object.entries(results.props)) warn(`${name} has ${props} props (> 12)`)
  for (const [name, count] of Object.entries(results.any)) warn(`${name} has ${count} 'any' annotation(s)`)
  for (const [name, count] of Object.entries(results.deepImports)) warn(`${name} has ${count} deep relative import(s)`)
  console.log(`PASS [structure] scanned ${walk(appDir).length} files; ${results.vhtml.length} unsanitized v-html, ${results.consoleLog.length} console.log`)
}
process.exit(failed ? 1 : 0)
