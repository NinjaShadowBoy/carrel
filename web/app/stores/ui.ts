import { store } from '~/lib/storage'
import { defineStore } from 'pinia'
import { reactive, ref, watch } from 'vue'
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
  // #slice rewards
  const studyRevision = ref(0)
  const mascotEnabled = ref(store.get<boolean>('carrel.mascot.enabled') ?? true)
  function setMascotEnabled(enabled: boolean) {
    mascotEnabled.value = enabled
    store.set('carrel.mascot.enabled', enabled)
  }

  // #end rewards
  const commandPaletteOpen = ref(false)
  // #slice assistant
  const assistantOpen = ref(false)
  const assistantPrefill = ref('')
  // #end assistant
  const dashboardFilter = ref<DashboardFilter>('all')
  const dashboardSort = ref<DashboardSort>('due')
  const dashboardView = ref<DashboardView>(store.get('carrel.dashboard.view') === 'list' ? 'list' : 'grid')
  watch(dashboardView, value => store.set('carrel.dashboard.view', value))
  const activeExamInProgress = ref(false)
  const reportOpen = ref(false)
  const reportJob = ref<string | null>(null)
  // #slice changelog
  const whatsNewOpen = ref(false)
  // #end changelog
  const toasts = reactive<Toast[]>([])

  // #slice assistant
  function openAssistant(prefill = '') {
    assistantPrefill.value = prefill
    assistantOpen.value = true
  }
  // #end assistant

  function openReport(jobId: string | null = null) {
    reportJob.value = jobId
    reportOpen.value = true
  }

  function pushToast(t: Omit<Toast, 'id'>, ms = t.kind === 'error' ? 0 : 4500) {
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
    // #slice rewards
    studyRevision,
    mascotEnabled,
    setMascotEnabled,
    // #end rewards
    commandPaletteOpen,
    // #slice assistant
    assistantOpen,
    assistantPrefill,
    // #end assistant
    dashboardFilter,
    dashboardSort,
    dashboardView,
    activeExamInProgress,
    reportOpen,
    reportJob,
    // #slice changelog
    whatsNewOpen,
    // #end changelog
    toasts,
    // #slice assistant
    openAssistant,
    // #end assistant
    openReport,
    pushToast,
    dismissToast,
    reportError,
    confirmDialog,
  }
})
