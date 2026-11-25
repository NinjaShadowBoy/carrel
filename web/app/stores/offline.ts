import { defineStore } from 'pinia'
import { reactive } from 'vue'
import { api, apiUrl, lessonAssetUrl, studyPaths } from '~/api/client'
import { store } from '~/lib/storage'

const DATA = 'carrel-data'
const KEPT_KEY = 'carrel.kept_courses'
const REFRESH_MS = 6 * 60 * 60 * 1000

interface KeptCourse {
  at: string
  lessons: number
}

export const useOfflineStore = defineStore('offline', () => {
  const supported =
    typeof window !== 'undefined' &&
    'serviceWorker' in navigator &&
    'caches' in window &&
    window.isSecureContext

  const kept = reactive<Record<string, KeptCourse>>(
    (store.get<Record<string, KeptCourse>>(KEPT_KEY) ?? {}) as Record<string, KeptCourse>,
  )
  const saving = reactive<Record<string, { done: number; total: number }>>({})

  function persist() {
    store.set(KEPT_KEY, kept)
  }

  async function keepCourse(id: string) {
    if (!supported || saving[id]) return
    saving[id] = { done: 0, total: 1 }
    try {
      const m = await api.offlineManifest(id)
      const paths = [
        studyPaths.app(),
        studyPaths.courses(),
        studyPaths.course(id),
        studyPaths.glossary(id),
        studyPaths.references(id),
        studyPaths.examSummary(id),
      ].map(apiUrl)
      for (const l of m.lessons) {
        paths.push(apiUrl(studyPaths.lesson(id, l.id)))
        for (const a of l.assets) paths.push(lessonAssetUrl(id, l.id, a))
      }
      for (const r of m.references) {
        for (const lang of m.langs) paths.push(apiUrl(studyPaths.reference(id, r.slug, lang)))
      }
      const progress = (saving[id] = { done: 0, total: paths.length })
      const cache = await caches.open(DATA)
      let failed = 0
      const queue = [...paths]
      await Promise.all(
        Array.from({ length: 4 }, async () => {
          for (let u = queue.shift(); u; u = queue.shift()) {
            try {
              const res = await fetch(u, { headers: { Accept: 'application/json' } })
              if (res.ok && res.headers.get('X-Carrel-Offline') !== '1') await cache.put(u, res)
              else failed++
            } catch {
              failed++
            }
            progress.done++
          }
        }),
      )
      if (failed) throw new Error(`${failed} of ${paths.length} pages could not be saved`)
      kept[id] = { at: new Date().toISOString(), lessons: m.lessons.length }
      persist()
    } finally {
      delete saving[id]
    }
  }

  async function forgetCourse(id: string) {
    delete kept[id]
    persist()
    if (!supported) return
    const cache = await caches.open(DATA)
    const course = new URL(apiUrl(studyPaths.course(id)), location.href).pathname
    for (const req of await cache.keys()) {
      const p = new URL(req.url).pathname
      if (p === course || p.startsWith(course + '/')) await cache.delete(req)
    }
  }

  async function forgetAll() {
    for (const k of Object.keys(kept)) delete kept[k]
    store.del(KEPT_KEY)
    if (typeof window !== 'undefined' && 'caches' in window) {
      await caches.delete(DATA).catch(() => false)
    }
  }

  async function refreshKept() {
    if (!supported) return
    const now = Date.now()
    for (const [id, k] of Object.entries(kept)) {
      if (now - Date.parse(k.at) < REFRESH_MS) continue
      try {
        await keepCourse(id)
      } catch {
        return
      }
    }
  }

  return { supported, kept, saving, keepCourse, forgetCourse, forgetAll, refreshKept }
})

export const offline = {
  get supported() { return useOfflineStore().supported },
  get kept() { return useOfflineStore().kept },
  get saving() { return useOfflineStore().saving },
}

export const keepCourse = (id: string) => useOfflineStore().keepCourse(id)
export const forgetCourse = (id: string) => useOfflineStore().forgetCourse(id)
export const forgetAll = () => useOfflineStore().forgetAll()
export const refreshKept = () => useOfflineStore().refreshKept()
