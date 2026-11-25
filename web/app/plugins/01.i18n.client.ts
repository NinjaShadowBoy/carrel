import { addCollection } from '@iconify/vue'
import lucideSubset from 'virtual:lucide-subset'
import { i18n } from '~/i18n'

export default defineNuxtPlugin(async (nuxtApp) => {
  addCollection(lucideSubset)
  nuxtApp.vueApp.use(i18n)

  const cfg = useRuntimeConfig()
  if (cfg.public.mock || import.meta.env.VITE_MOCK === '1') {
    const { installMock } = await import('~/mock')
    installMock()
  }
})
