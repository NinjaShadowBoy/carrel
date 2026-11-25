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
