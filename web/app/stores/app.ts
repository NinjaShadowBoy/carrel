import { defineStore } from 'pinia'
import { computed, ref } from 'vue'
import { api, ApiError, clearPrefetchCache, net } from '~/api/client'
import type { AppInfo, Settings } from '~/api/types'
import { setLocale } from '~/i18n'
import { onPairedDevice } from '~/lib/pwa'
import { refreshKept } from './offline'
import { useLibraryStore } from './library'
import { useCourseStore } from './course'
import { useDataCacheStore } from './cache'
import { useJobsStore } from './jobs'

const DEVICE_JOBS = new Set(['lesson.create', 'lesson.translate', 'bank.extend', 'exam.grade'])

let settingsSeq = 0
let loadSeq = 0
let mediaListenerBound = false

export const useAppStore = defineStore('app', () => {
  const info = ref<AppInfo | null>(null)
  const loading = ref(false)
  const error = ref<string | null>(null)
  const dark = ref(false)
  const unpaired = ref(false)

  const onDevice = computed(() => !!info.value?.device)
  const canStudy = computed(
    () => !net.offline && !net.browserOffline && (!info.value?.device || info.value.device.scope !== 'read'),
  )

  function canStart(type: string) {
    return !info.value?.device || (canStudy.value && DEVICE_JOBS.has(type))
  }

  function applyTheme() {
    if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') return
    const media = window.matchMedia('(prefers-color-scheme: dark)')
    if (!mediaListenerBound) {
      mediaListenerBound = true
      media.addEventListener('change', () => applyTheme())
    }
    const theme = info.value?.settings.theme ?? 'system'
    const root = document.documentElement
    if (theme === 'system') delete root.dataset.theme
    else root.dataset.theme = theme
    dark.value = theme === 'dark' || (theme === 'system' && media.matches)
    root.classList.toggle('dark', dark.value)
  }

  function syncLocaleAndTheme() {
    applyTheme()
    if (info.value) setLocale(info.value.settings.ui_lang)
  }

  // The newest load. Callers of an older one wait for it, so nobody decides
  // where to go from an answer that was thrown away.
  let latestLoad: Promise<AppInfo | null> = Promise.resolve(null)

  function loadApp(refresh = false): Promise<AppInfo | null> {
    latestLoad = fetchApp(refresh)
    return latestLoad
  }

  /** The app info, joining a load already under way instead of starting one. */
  async function ensureApp(): Promise<AppInfo | null> {
    if (info.value) return info.value
    return loading.value ? latestLoad : loadApp()
  }

  async function fetchApp(refresh: boolean): Promise<AppInfo | null> {
    const myLoad = ++loadSeq
    const startSettingsSeq = settingsSeq
    loading.value = true
    try {
      const fresh = await api.app(refresh)
      if (myLoad !== loadSeq) return info.value ?? latestLoad
      info.value =
        settingsSeq !== startSettingsSeq && info.value
          ? { ...fresh, settings: info.value.settings }
          : fresh
      error.value = null
      unpaired.value = false
      syncLocaleAndTheme()
      if (info.value.device) {
        onPairedDevice()
        if (!net.offline && !net.browserOffline) void refreshKept()
      }
    } catch (e) {
      if (myLoad !== loadSeq) return info.value ?? latestLoad
      if (e instanceof ApiError && e.status === 401) {
        unpaired.value = true
        error.value = null
        return null
      }
      error.value = e instanceof Error ? e.message : String(e)
    } finally {
      if (myLoad === loadSeq) loading.value = false
    }
    return info.value
  }

  async function saveSettings(patch: Partial<Settings>) {
    const mySeq = ++settingsSeq
    const prevSettings = info.value ? { ...info.value.settings } : null
    if (info.value) {
      info.value.settings = { ...info.value.settings, ...patch }
      syncLocaleAndTheme()
    }
    try {
      const saved = await api.saveSettings(patch)
      if (mySeq === settingsSeq) {
        info.value = saved
      } else if (info.value) {
        info.value = { ...saved, settings: info.value.settings }
      }
      syncLocaleAndTheme()
    } catch (e) {
      // Roll back optimistic state if this was still the latest write.
      if (mySeq === settingsSeq && info.value && prevSettings) {
        info.value.settings = prevSettings
        syncLocaleAndTheme()
      }
      throw e
    }
  }

  function setInfo(next: AppInfo) {
    const prevLib = info.value?.library
    info.value = next
    syncLocaleAndTheme()
    if (prevLib && next.library?.path !== prevLib.path) {
      clearPrefetchCache()
      useDataCacheStore().clear()
      useLibraryStore().reset()
      useCourseStore().clearCache()
      useJobsStore().reset()
    }
  }

  async function switchLibrary(path: string, create = false) {
    const next = await api.openLibrary(path, create)
    clearPrefetchCache()
    useDataCacheStore().clear()
    useLibraryStore().reset()
    useCourseStore().clearCache()
    useJobsStore().reset()
    info.value = next
    syncLocaleAndTheme()
    return next
  }

  return {
    info,
    loading,
    error,
    dark,
    unpaired,
    onDevice,
    canStudy,
    canStart,
    applyTheme,
    syncLocaleAndTheme,
    loadApp,
    ensureApp,
    saveSettings,
    setInfo,
    switchLibrary,
  }
})

// Reactive compatibility facade for modules & composables outside setup()
export const app = {
  get info() { return useAppStore().info },
  set info(v: AppInfo | null) { useAppStore().info = v },
  get loading() { return useAppStore().loading },
  set loading(v: boolean) { useAppStore().loading = v },
  get error() { return useAppStore().error },
  set error(v: string | null) { useAppStore().error = v },
  get dark() { return useAppStore().dark },
  set dark(v: boolean) { useAppStore().dark = v },
  get unpaired() { return useAppStore().unpaired },
  set unpaired(v: boolean) { useAppStore().unpaired = v },
}

export const onDevice = () => useAppStore().onDevice
export const canStudy = () => useAppStore().canStudy
export const canStart = (type: string) => useAppStore().canStart(type)
export const loadApp = (refresh = false) => useAppStore().loadApp(refresh)
export const saveSettings = (patch: Partial<Settings>) => useAppStore().saveSettings(patch)
export const setInfo = (next: AppInfo) => useAppStore().setInfo(next)
