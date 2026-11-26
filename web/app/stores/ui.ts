import { defineStore } from 'pinia'
import { reactive, ref } from 'vue'
import type { RouteLocationRaw } from 'vue-router'
import { createConfirm } from '@ui-sdk/vue/alert-dialog'
import { ApiError } from '~/api/client'
import { store } from '~/lib/storage'
import { useAppStore } from './app'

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

export type BarRect = { top: number; left: number; width: number } | null

const MASCOT_ENABLED_KEY = 'carrel.mascot.enabled'
let toastSeq = 0

export const uiConfirm = createConfirm<ConfirmRequest>()

export const useUiStore = defineStore('ui', () => {
  const commandPaletteOpen = ref(false)
  const mascotEnabled = ref(store.get<boolean>(MASCOT_ENABLED_KEY) ?? true)
  const mascotBar = ref<BarRect>(null)
  const reportOpen = ref(false)
  const reportJob = ref<string | null>(null)
  const whatsNewOpen = ref(false)
  const toasts = reactive<Toast[]>([])

  function setMascotEnabled(on: boolean) {
    mascotEnabled.value = on
    store.set(MASCOT_ENABLED_KEY, on)
  }

  function setMascotBar(rect: BarRect) {
    mascotBar.value = rect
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

  function reportError(e: unknown, title?: string, onRefresh?: () => void): null {
    if (e instanceof ApiError && e.status === 403 && useAppStore().isGuest) return null
    if (e instanceof ApiError && e.code === 'STALE_VERSION') {
      pushToast({
        kind: 'error',
        title: e.message || 'This changed elsewhere',
        body: e.hint ?? 'Refresh to load the latest changes, then try again.',
        link: {
          label: 'Refresh',
          action: onRefresh ?? (() => window.location.reload()),
        },
      })
      return null
    }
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
    mascotEnabled,
    mascotBar,
    reportOpen,
    reportJob,
    whatsNewOpen,
    toasts,
    setMascotEnabled,
    setMascotBar,
    openReport,
    pushToast,
    dismissToast,
    reportError,
    confirmDialog,
  }
})
