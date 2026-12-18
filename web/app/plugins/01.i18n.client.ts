import { addCollection } from '@iconify/vue'
import lucideSubset from 'virtual:lucide-subset'
import { i18n } from '~/i18n'

export default defineNuxtPlugin((nuxtApp) => {
  addCollection(lucideSubset)
  nuxtApp.vueApp.use(i18n)
})
