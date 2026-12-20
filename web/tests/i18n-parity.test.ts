import { readdirSync, readFileSync, statSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { describe, expect, it } from 'vitest'
import en from '../app/i18n/en'
import fr from '../app/i18n/fr'

const APP_ROOT = resolve(__dirname, '../app')
const PROVIDERS_DIR = join(APP_ROOT, 'assets/providers')

function flatten(obj: Record<string, unknown>, prefix = '', out: Record<string, string> = {}): Record<string, string> {
  for (const [k, v] of Object.entries(obj)) {
    const key = prefix ? `${prefix}.${k}` : k
    if (v && typeof v === 'object' && !Array.isArray(v)) {
      flatten(v as Record<string, unknown>, key, out)
    } else {
      out[key] = String(v)
    }
  }
  return out
}

function walkSource(dir: string, out: string[] = []): string[] {
  for (const name of readdirSync(dir)) {
    if (name === 'i18n' || name === 'node_modules') continue
    const p = join(dir, name)
    if (statSync(p).isDirectory()) walkSource(p, out)
    else if (/\.(vue|ts|js)$/.test(name)) out.push(p)
  }
  return out
}

function placeholders(str: string): string[] {
  return [...str.matchAll(/\{([a-zA-Z0-9_]+)\}/g)].map((m) => m[1]!).sort()
}

describe('i18n EN/FR parity and coverage', () => {
  const enFlat = flatten(en as unknown as Record<string, unknown>)
  const frFlat = flatten(fr as unknown as Record<string, unknown>)

  it('keeps identical key sets in en.ts and fr.ts', () => {
    const onlyEn = Object.keys(enFlat).filter((k) => !(k in frFlat)).sort()
    const onlyFr = Object.keys(frFlat).filter((k) => !(k in enFlat)).sort()
    expect(onlyEn).toEqual([])
    expect(onlyFr).toEqual([])
  })

  it('keeps identical interpolation placeholders and plural branch counts', () => {
    const phDiffs: string[] = []
    const pluralDiffs: string[] = []
    for (const k of Object.keys(enFlat)) {
      if (!(k in frFlat)) continue
      const ep = placeholders(enFlat[k]!).join(',')
      const fp = placeholders(frFlat[k]!).join(',')
      if (ep !== fp) phDiffs.push(`${k}: en=[${ep}] fr=[${fp}]`)
      const ec = enFlat[k]!.split('|').length
      const fc = frFlat[k]!.split('|').length
      if (ec !== fc) pluralDiffs.push(`${k}: en=${ec} fr=${fc}`)
    }
    expect(phDiffs).toEqual([])
    expect(pluralDiffs).toEqual([])
  })

  it('defines every static t(...) / $t(...) key referenced in web/app', () => {
    const missing = new Set<string>()
    for (const file of walkSource(APP_ROOT)) {
      const text = readFileSync(file, 'utf8')
      for (const m of text.matchAll(/(?<![\w.])(?:\$t|te|t)\(\s*['"]([a-zA-Z0-9_.-]+)['"]/g)) {
        const key = m[1]!
        if (!(key in enFlat) || !(key in frFlat)) {
          missing.add(`${key} (${file.slice(APP_ROOT.length + 1)})`)
        }
      }
    }
    expect([...missing].sort()).toEqual([])
  })

  it('provides non-empty aiSetup.about descriptions for every provider icon plus http', () => {
    const ids = readdirSync(PROVIDERS_DIR)
      .filter((f) => /\.(svg|png)$/.test(f))
      .map((f) => f.replace(/\.(svg|png)$/, ''))
    ids.push('http')
    const missing = ids.filter((id) => {
      const k = `aiSetup.about.${id}`
      return !enFlat[k]?.trim() || !frFlat[k]?.trim()
    })
    expect(missing).toEqual([])
  })

  it('has human-readable settings.jobType entries for known backend tasks', () => {
    const tasks = [
      'course_plan',
      'lesson_create',
      'lesson_translate',
      'thread_answer',
      'bank_build',
      'bank_extend',
      'exam_grade',
      'reference_create',
      'resources_find',
      'materials_digest',
      'materials_classify',
      'diagram_redraw',
      'icon_generate',
      'text_polish',
      'tools_d2',
      'tools_pdf',
      'tools_opencode',
      'chat_turn',
    ]
    const missing = tasks.filter((t) => {
      const k = `settings.jobType.${t}`
      return !enFlat[k]?.trim() || !frFlat[k]?.trim()
    })
    expect(missing).toEqual([])
  })
})
