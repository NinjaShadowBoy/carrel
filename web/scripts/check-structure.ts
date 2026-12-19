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
const SANITIZER_IMPORT =
  /^\s*import\s+[\s\S]*?\b(?:DOMPurify|sanitizeDiagramSvg|sanitizeCourseSvg|renderCarrel|renderInline)\b[\s\S]*?\s+from\s+['"][^'"]+['"]/m
const SANITIZER_CALL = /\b(?:DOMPurify\.sanitize|sanitizeDiagramSvg|sanitizeCourseSvg|renderCarrel|renderInline)\s*\(/

function extractPropNames(scriptCode: string): Set<string> {
  const out = new Set<string>()
  const m = scriptCode.match(/defineProps\s*<\{([\s\S]*?)\}>\s*\(|defineProps\s*\(\s*\{([\s\S]*?)\}\s*\)/)
  const body = m?.[1] ?? m?.[2] ?? ''
  for (const pm of body.matchAll(/(?:^|[,;\n])\s*(\w+)\??\s*:/g)) {
    if (pm[1]) out.add(pm[1])
  }
  return out
}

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

  const scriptMatch = text.match(/<script\b[^>]*>([\s\S]*?)<\/script>/)
  const scriptCode = (scriptMatch?.[1] ?? text)
    .replace(/\/\*[\s\S]*?\*\//g, '')
    .replace(/\/\/[^\n]*/g, '')
  const hasSanitizerImport = SANITIZER_IMPORT.test(scriptCode)
  const hasScriptSanitizerCall = SANITIZER_CALL.test(scriptCode)
  const propNames = extractPropNames(scriptCode)

  for (const m of text.matchAll(/\bv-html\s*=\s*(?:"([^"]*)"|'([^']*)')/g)) {
    const expr = (m[1] ?? m[2] ?? '').trim()
    const isDirectProp = /^props\.\w+$/.test(expr) || (/^\w+$/.test(expr) && propNames.has(expr))
    const sanitizedHere = hasSanitizerImport && (hasScriptSanitizerCall || SANITIZER_CALL.test(expr))
    if ((isDirectProp || !sanitizedHere) && !results.vhtml.includes(name)) {
      results.vhtml.push(name)
    }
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

  // Ratchet: metrics may shrink but never grow. Refresh deliberately with
  // `--update` after reviewing the diff of structure-baseline.json.
  if (!existsSync(baselinePath)) {
    fail('structure-baseline.json is missing; run `bun run check:structure -- --update` and commit it')
  } else {
    const baseline = JSON.parse(readFileSync(baselinePath, 'utf8')) as Baseline
    const ratchetMap = (label: string, current: Record<string, number>, previous: Record<string, number>) => {
      for (const [name, value] of Object.entries(current)) {
        const before = previous[name]
        if (before === undefined) fail(`${label}: new entry ${name} (${value}); run --update only after review`)
        else if (value > before) fail(`${label}: ${name} grew ${before} -> ${value}`)
      }
    }
    ratchetMap('file length', results.longFiles, baseline.longFiles)
    ratchetMap('props count', results.props, baseline.props)
    ratchetMap('any annotations', results.any, baseline.any)
    ratchetMap('deep imports', results.deepImports, baseline.deepImports)
    const ratchetList = (label: string, current: string[], previous: string[]) => {
      for (const entry of current) if (!previous.includes(entry)) fail(`${label}: new entry ${entry}`)
    }
    ratchetList('console.log', results.consoleLog, baseline.consoleLog)
    ratchetList('unsanitized v-html', results.vhtml, baseline.vhtml)
  }
  console.log(`PASS [structure] scanned ${walk(appDir).length} files; ${results.vhtml.length} unsanitized v-html, ${results.consoleLog.length} console.log`)
}
process.exit(failed ? 1 : 0)
