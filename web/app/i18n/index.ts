import { createI18n } from 'vue-i18n'
import en from './en'
import fr from './fr'
import { store } from '../lib/storage'

export type MessageSchema = typeof en
export type UiLang = 'fr' | 'en'

function initial(): UiLang {
  const saved = store.get<UiLang>('carrel.ui_lang')
  if (saved === 'fr' || saved === 'en') return saved
  return navigator.language?.toLowerCase().startsWith('fr') ? 'fr' : 'en'
}

export const i18n = createI18n<[MessageSchema], UiLang, false>({
  legacy: false,
  globalInjection: true,
  locale: initial(),
  fallbackLocale: 'en',
  messages: { en, fr },
})

export function setLocale(l: UiLang) {
  i18n.global.locale.value = l
  document.documentElement.lang = l
  store.set('carrel.ui_lang', l)
}
document.documentElement.lang = i18n.global.locale.value
