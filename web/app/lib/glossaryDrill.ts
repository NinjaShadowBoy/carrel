/** Zero-token glossary drills: pure deck construction, no Vue or network. */
import type { GlossaryTerm, Lang, Text } from '../api/types'
import { tx } from './text'

export type DrillMode = 'term_def' | 'def_term' | 'bilingual' | 'cloze'
export type DrillStyle = 'flashcard' | 'mcq'

export interface DrillCard {
  id: string
  mode: DrillMode
  prompt: string
  promptLang?: Lang
  answer: string
  answerLang?: Lang
  extra?: string
  options?: string[]
  correctIndex?: number
  source?: string
}

/** A plain string only exists in the course's primary language (formats.md). */
function textIn(t: Text | null | undefined, lang: Lang, primary: Lang): string {
  if (t == null) return ''
  if (typeof t === 'string') return lang === primary ? t : ''
  return t[lang] ?? ''
}

function rng(seed?: number): () => number {
  if (seed === undefined) return Math.random
  let s = seed >>> 0
  return () => {
    s = (s + 0x6d2b79f5) >>> 0
    let t = s
    t = Math.imul(t ^ (t >>> 15), t | 1)
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61)
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296
  }
}

function shuffle<T>(items: T[], rnd: () => number): T[] {
  const out = [...items]
  for (let i = out.length - 1; i > 0; i--) {
    const j = Math.floor(rnd() * (i + 1))
    ;[out[i], out[j]] = [out[j]!, out[i]!]
  }
  return out
}

/** Up to four distinct choices, answer included, with its final index. */
function choices(answer: string, pool: string[], rnd: () => number): Pick<DrillCard, 'options' | 'correctIndex'> {
  const seen = new Set([answer])
  const distractors: string[] = []
  for (const value of shuffle(pool, rnd)) {
    const v = value.trim()
    if (!v || v === answer || seen.has(v)) continue
    seen.add(v)
    distractors.push(v)
    if (distractors.length === 3) break
  }
  const options = shuffle([answer, ...distractors], rnd)
  return { options, correctIndex: options.indexOf(answer) }
}

export function availableModes(terms: GlossaryTerm[], langs: Lang[]): DrillMode[] {
  const modes: DrillMode[] = ['term_def', 'def_term']
  const primary = langs[0] ?? 'en'
  const other = langs[1]
  if (other && langs.length > 1) {
    const bilingual = terms.filter(
      (t) => textIn(t.term, primary, primary) && textIn(t.term, other, primary),
    )
    if (bilingual.length >= 2) modes.push('bilingual')
  }
  if (terms.filter((t) => tx(t.definition, primary, primary)).length >= 2) modes.push('cloze')
  return modes
}

const isBoundary = (ch: string | undefined) => ch === undefined || !/[\p{L}\p{N}]/u.test(ch)

/** Replace whole-word/phrase matches of `needle` in `text` with the blank. */
function blankMatches(text: string, needle: string): { prompt: string; answer: string; count: number } {
  const answer = needle.trim()
  if (!answer) return { prompt: text, answer, count: 0 }
  const lower = text.toLocaleLowerCase()
  const target = answer.toLocaleLowerCase()
  let out = ''
  let cursor = 0
  let search = 0
  let count = 0
  for (;;) {
    const i = lower.indexOf(target, search)
    if (i < 0) break
    const end = i + target.length
    if (isBoundary(text[i - 1]) && isBoundary(text[end])) {
      out += text.slice(cursor, i) + '_____'
      cursor = end
      search = end
      count++
    } else {
      search = i + 1
    }
  }
  return { prompt: out + text.slice(cursor), answer, count }
}

/** Longest content word outside LaTeX/math and HTML, or '' when none is safe. */
function longestContentWord(text: string): string {
  const clean = text.replace(/\$[^$]*\$/g, ' ').replace(/<[^>]*>/g, ' ')
  let best = ''
  for (const m of clean.matchAll(/[\p{L}\p{N}]{5,}/gu)) {
    if (m[0].length > best.length) best = m[0]
  }
  return best
}

export function buildDrillDeck(
  terms: GlossaryTerm[],
  opts: { mode: DrillMode; lang: Lang; primary: Lang; langs: Lang[]; seed?: number },
): DrillCard[] {
  const rnd = rng(opts.seed)
  const pool = shuffle(
    terms.filter((t) => tx(t.term, opts.lang, opts.primary) || tx(t.definition, opts.lang, opts.primary)),
    rnd,
  )
  const otherLang = opts.langs.find((l) => l !== opts.lang) ?? (opts.lang === 'fr' ? 'en' : 'fr')

  const cards: DrillCard[] = []
  for (const [i, t] of pool.entries()) {
    const source = t.source || undefined
    if (opts.mode === 'term_def' || opts.mode === 'def_term') {
      const front = tx(opts.mode === 'term_def' ? t.term : t.definition, opts.lang, opts.primary)
      const back = tx(opts.mode === 'term_def' ? t.definition : t.term, opts.lang, opts.primary)
      if (!front || !back) continue
      const candidates =
        opts.mode === 'term_def'
          ? pool.map((o) => tx(o.definition, opts.lang, opts.primary))
          : pool.map((o) => tx(o.term, opts.lang, opts.primary))
      cards.push({
        id: t.id,
        mode: opts.mode,
        prompt: front,
        promptLang: opts.lang,
        answer: back,
        answerLang: opts.lang,
        source,
        ...choices(back, candidates, rnd),
      })
      continue
    }

    if (opts.mode === 'bilingual') {
      const from = i % 2 === 0 ? opts.lang : otherLang
      const to = i % 2 === 0 ? otherLang : opts.lang
      const prompt = textIn(t.term, from, opts.primary)
      const answer = textIn(t.term, to, opts.primary)
      if (!prompt || !answer) continue
      cards.push({
        id: t.id,
        mode: opts.mode,
        prompt,
        promptLang: from,
        answer,
        answerLang: to,
        extra: tx(t.definition, to, opts.primary) || undefined,
        source,
        ...choices(answer, pool.map((o) => textIn(o.term, to, opts.primary)), rnd),
      })
      continue
    }

    // cloze
    const definition = tx(t.definition, opts.lang, opts.primary)
    if (!definition) continue
    const term = tx(t.term, opts.lang, opts.primary)
    let masked = blankMatches(definition, term)
    if (!masked.count) {
      const word = longestContentWord(definition)
      if (word) masked = blankMatches(definition, word)
    }
    const prompt = masked.count ? masked.prompt : `_____ : ${definition}`
    const answer = masked.count ? masked.answer : term
    if (!answer) continue
    cards.push({
      id: t.id,
      mode: opts.mode,
      prompt,
      promptLang: opts.lang,
      answer,
      answerLang: opts.lang,
      extra: definition,
      source,
      ...choices(answer, pool.map((o) => tx(o.term, opts.lang, opts.primary)), rnd),
    })
  }
  return cards
}

/** Case-, accent- and punctuation-tolerant comparison for typed answers. */
export function checkTypedAnswer(input: string, expected: string): boolean {
  const norm = (s: string) =>
    s
      .normalize('NFD')
      .replace(/[\u0300-\u036f]/g, '')
      .toLocaleLowerCase()
      .replace(/[^\p{L}\p{N}\s]/gu, ' ')
      .replace(/\s+/g, ' ')
      .trim()
  const a = norm(input)
  return a.length > 0 && a === norm(expected)
}
