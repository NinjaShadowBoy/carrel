import { defineStore } from 'pinia'
import { reactive, ref } from 'vue'
import type { RouteLocationRaw } from 'vue-router'
import { createConfirm } from '@ui-sdk/vue/alert-dialog'
import { ApiError } from '~/api/client'

export interface ConfirmRequest {
  title: string
  description?: string
  confirmLabel?: string
  cancelLabel?: string
  danger?: boolean
}

export interface Toast {
  id: number
  kind: 'ok' | 'error' | 'info'
  title: string
  body?: string
  link?: { label: string; to?: RouteLocationRaw; action?: () => void }
  color?: string
}

let toastSeq = 0

export type DashboardFilter = 'all' | 'due' | 'in_progress' | 'completed'
export type DashboardSort = 'due' | 'alpha' | 'progress'
export type DashboardView = 'grid' | 'list'

export const uiConfirm = createConfirm<ConfirmRequest>()

export const useUiStore = defineStore('ui', () => {
  const commandPaletteOpen = ref(false)
  const assistantOpen = ref(false)
  const assistantPrefill = ref('')
  const dashboardFilter = ref<DashboardFilter>('all')
  const dashboardSort = ref<DashboardSort>('due')
  const dashboardView = ref<DashboardView>('grid')
  const activeExamInProgress = ref(false)
  const reportOpen = ref(false)
  const reportJob = ref<string | null>(null)
  const whatsNewOpen = ref(false)
  const toasts = reactive<Toast[]>([])

  function openAssistant(prefill = '') {
    assistantPrefill.value = prefill
    assistantOpen.value = true
  }

  function openReport(jobId: string | null = null) {
    reportJob.value = jobId
    reportOpen.value = true
  }

  function pushToast(t: Omit<Toast, 'id'>, ms = t.kind === 'error' ? 12000 : 7000) {
    const id = ++toastSeq
    toasts.push({ ...t, id })
    if (toasts.length > 4) toasts.shift()
    if (ms > 0) setTimeout(() => dismissToast(id), ms)
    return id
  }

  function dismissToast(id: number) {
    const i = toasts.findIndex((t) => t.id === id)
    if (i >= 0) toasts.splice(i, 1)
  }

  function reportError(e: unknown, title?: string): null {
    const msg = e instanceof Error ? e.message : String(e)
    const hint = e instanceof ApiError ? e.hint : undefined
    const body = title
      ? [msg, hint].filter(Boolean).join(' ')
      : hint
    pushToast({
      kind: 'error',
      title: title ?? msg,
      body: body || undefined,
    })
    return null
  }

  function confirmDialog(req: ConfirmRequest | string): Promise<boolean> {
    return uiConfirm(typeof req === 'string' ? { title: req } : req)
  }

  return {
    commandPaletteOpen,
    assistantOpen,
    assistantPrefill,
    dashboardFilter,
    dashboardSort,
    dashboardView,
    activeExamInProgress,
    reportOpen,
    reportJob,
    whatsNewOpen,
    toasts,
    openAssistant,
    openReport,
    pushToast,
    dismissToast,
    reportError,
    confirmDialog,
  }
})
