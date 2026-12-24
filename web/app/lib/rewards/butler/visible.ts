import { computed } from 'vue'
import { useAppStore } from '~/stores/app'
import { useUiStore } from '~/stores/ui'

/** The saved setting, or this browser's older choice until one is saved. */
export function useButlerVisible() {
  const appStore = useAppStore()
  const uiStore = useUiStore()
  return computed(() => appStore.info?.settings.show_butler ?? uiStore.mascotEnabled)
}
