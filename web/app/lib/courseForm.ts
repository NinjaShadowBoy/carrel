import type { Course, Lang, NewCourse } from '../api/types'

export type LangChoice = 'fr' | 'en' | 'both'

export function resolveLanguages(choice: LangChoice, primary: Lang): Lang[] {
  return choice === 'both' ? (primary === 'fr' ? ['fr', 'en'] : ['en', 'fr']) : [choice]
}

export function langChoiceFromList(languages: Lang[]): LangChoice {
  return languages.length > 1 ? 'both' : languages[0] ?? 'en'
}

export function parseMaterialGlobs(value: string): string[] {
  return value.split(/\r?\n|,/).map((item) => item.trim()).filter(Boolean)
}

export function buildModeItems(t: (key: string) => string) {
  return (['materials', 'mixed', 'sources'] as const).map((mode) => ({
    label: t(`mode.${mode}`), description: t(`mode.${mode}Hint`), value: mode,
  })) satisfies { label: string; description: string; value: Course['mode'] | NewCourse['mode'] }[]
}

export function buildLangItems(t: (key: string) => string) {
  return (['fr', 'en', 'both'] as const).map((lang) => ({
    label: t(`wizard.language.${lang}`), description: t(`wizard.language.${lang}Hint`), value: lang,
  }))
}

/** Suggest a concise course acronym (up to 6 chars) from its title or folder name. */
export function suggestShortCode(title: string): string {
  const clean = title.trim()
  if (!clean) return ''
  const words = clean.split(/[\s\-_:/]+/).filter((w) => w.length > 0)
  if (words.length >= 2) {
    const letters = words
      .filter((w) => !/^(de|du|des|la|le|les|et|of|the|and|for|in|to|a|an)$/i.test(w))
      .map((w) => (/[0-9]/.test(w) ? w.toUpperCase().slice(0, 3) : w[0]!.toUpperCase()))
      .join('')
    if (letters.length >= 2) return letters.slice(0, 6)
  }
  return clean.replace(/[^a-zA-Z0-9]/g, '').toUpperCase().slice(0, 6)
}

/** Days until a YYYY-MM-DD exam date relative to today (negative if past, null if invalid). */
export function daysUntilDate(isoDate: string): number | null {
  if (!/^\d{4}-\d{2}-\d{2}$/.test(isoDate)) return null
  const [y, m, d] = isoDate.split('-').map(Number)
  const target = new Date(y!, m! - 1, d!)
  if (Number.isNaN(target.getTime())) return null
  const now = new Date()
  const today = new Date(now.getFullYear(), now.getMonth(), now.getDate())
  return Math.round((target.getTime() - today.getTime()) / 86_400_000)
}
