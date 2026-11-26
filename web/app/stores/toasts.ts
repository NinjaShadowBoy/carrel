import { computed } from 'vue'
import { useUiStore, type Toast } from './ui'

export const toasts = computed(() => useUiStore().toasts)
export const toast = (t: Omit<Toast, 'id'>, ms?: number) => useUiStore().pushToast(t, ms)
export const dismiss = (id: number) => useUiStore().dismissToast(id)
export const reportError = (e: unknown, title?: string, onRefresh?: () => void): null =>
  useUiStore().reportError(e, title, onRefresh)
