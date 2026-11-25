import { computed } from 'vue'
import { useUiStore } from './ui'

export const reportOpen = computed({
  get: () => useUiStore().reportOpen,
  set: (v: boolean) => { useUiStore().reportOpen = v },
})
export const reportJob = computed({
  get: () => useUiStore().reportJob,
  set: (v: string | null) => { useUiStore().reportJob = v },
})
export const openReport = (jobId: string | null = null) => useUiStore().openReport(jobId)
