import { computed } from 'vue'
import { useUiStore } from './ui'

export const whatsNewOpen = computed({
  get: () => useUiStore().whatsNewOpen,
  set: (v: boolean) => { useUiStore().whatsNewOpen = v },
})
