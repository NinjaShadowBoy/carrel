import type { Lang, Text } from '../api/types'

export interface Resolved {
  text: string
  /** language the text is actually in (null for a plain string) */
  lang: Lang | null
  /** true when shown in another language than the one asked for */
  fallback: boolean
}

/**
 * formats.md: if string, return it; else t[L], else t[primary], else the first value.
 * A plain string is in the primary language, so it is a fallback when L differs.
 */
export function resolveText(t: Text | null | undefined, lang: Lang, primary: Lang): Resolved {
  if (t == null) return { text: '', lang: null, fallback: false }
  if (typeof t === 'string') return { text: t, lang: primary, fallback: lang !== primary }
  const order: Lang[] = [lang, primary, 'fr', 'en']
  for (const l of order) {
    const v = t[l]
    if (v != null && v !== '') return { text: v, lang: l, fallback: l !== lang }
  }
  return { text: '', lang: null, fallback: false }
}

/** Plain string for attributes, titles, search. */
export function tx(t: Text | null | undefined, lang: Lang, primary: Lang = lang): string {
  return resolveText(t, lang, primary).text
}

/** Both language versions, primary first; one entry when they are equal or one is missing. */
export function bothTexts(t: Text | null | undefined, primary: Lang): { lang: Lang | null; text: string }[] {
  if (t == null) return []
  if (typeof t === 'string') return [{ lang: null, text: t }]
  const other: Lang = primary === 'fr' ? 'en' : 'fr'
  const out: { lang: Lang | null; text: string }[] = []
  for (const l of [primary, other]) {
    const v = t[l]
    if (v && !out.some((o) => o.text === v)) out.push({ lang: l, text: v })
  }
  return out
}

/** Text value as a searchable lowercase string, all languages. */
export function searchable(t: Text | null | undefined): string {
  if (t == null) return ''
  if (typeof t === 'string') return t.toLowerCase()
  return Object.values(t).join(' ').toLowerCase()
}
