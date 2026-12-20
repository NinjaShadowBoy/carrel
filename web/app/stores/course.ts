import { defineStore } from 'pinia'
import { computed, inject, provide, ref, shallowRef, watch, type ComputedRef, type InjectionKey, type Ref } from 'vue'
import { api } from '~/api/client'
import type { CourseDetail, Lang } from '~/api/types'
import { store } from '~/lib/storage'
import { useAppStore } from './app'
import { useLibraryStore } from './library'

export type ContentLang = Lang | 'both'

export interface CourseCtx {
  id: Ref<string>
  course: Ref<CourseDetail | null>
  contentLang: Ref<ContentLang>
  lang: ComputedRef<Lang>
  primary: ComputedRef<Lang>
  bilingual: ComputedRef<boolean>
  reload: () => Promise<void>
  attach: Ref<string[]>
  withAttach: (p?: Record<string, unknown>) => Record<string, unknown>
}

export const useCourseStore = defineStore('course', () => {
  const byId = shallowRef<Record<string, CourseDetail>>({})
  const loadingId = ref<string | null>(null)
  const errorById = shallowRef<Record<string, string | null>>({})

  function cached(id: string): CourseDetail | null {
    return byId.value[id] ?? null
  }

  async function fetchCourse(id: string, force = false): Promise<CourseDetail | null> {
    if (!force && byId.value[id]) return byId.value[id]!
    loadingId.value = id
    try {
      const detail = await api.course(id)
      byId.value = { ...byId.value, [id]: detail }
      errorById.value = { ...errorById.value, [id]: null }
      useLibraryStore().rememberCourse(detail)
      return detail
    } catch (e) {
      errorById.value = { ...errorById.value, [id]: e instanceof Error ? e.message : String(e) }
      return byId.value[id] ?? null
    } finally {
      if (loadingId.value === id) loadingId.value = null
    }
  }

  function setCourse(c: CourseDetail) {
    byId.value = { ...byId.value, [c.id]: c }
    useLibraryStore().rememberCourse(c)
  }

  function invalidate(id: string) {
    if (byId.value[id]) void fetchCourse(id, true)
  }

  function clearCache() {
    byId.value = {}
    errorById.value = {}
    loadingId.value = null
  }

  return {
    byId,
    loadingId,
    errorById,
    cached,
    fetchCourse,
    setCourse,
    invalidate,
    clearCache,
  }
})

const KEY: InjectionKey<CourseCtx> = Symbol('course')

export function provideCourse(
  id: Ref<string>,
  course: Ref<CourseDetail | null>,
  reload: () => Promise<void>,
): CourseCtx {
  const appStore = useAppStore()
  const contentLang = ref<ContentLang>('en')
  const primary = computed<Lang>(() => course.value?.primary_language ?? 'en')
  const bilingual = computed(() => (course.value?.languages.length ?? 0) > 1)

  const pick = (): ContentLang => {
    const c = course.value
    if (!c) return contentLang.value
    const saved = store.get<ContentLang>(`carrel.content.${c.id}`)
    if (saved === 'both' && c.languages.length > 1) return saved
    if (saved && saved !== 'both' && c.languages.includes(saved)) return saved
    const ui = appStore.info?.settings.ui_lang
    if (ui && c.languages.includes(ui)) return ui
    return c.primary_language
  }

  watch(
    () => course.value?.id,
    () => {
      contentLang.value = pick()
    },
    { immediate: true },
  )
  watch(contentLang, (v) => {
    if (course.value) store.set(`carrel.content.${course.value.id}`, v)
  })

  const attach = ref<string[]>([])
  watch(
    () => course.value?.id,
    (cid) => {
      attach.value = (cid && store.get<string[]>(`carrel.attach.${cid}`)) || []
    },
    { immediate: true },
  )
  watch(attach, (v) => {
    if (course.value) store.set(`carrel.attach.${course.value.id}`, v)
  })

  const ctx: CourseCtx = {
    attach,
    withAttach: (p = {}) => (attach.value.length ? { ...p, attach: [...attach.value] } : p),
    id,
    course,
    contentLang,
    lang: computed(() => (contentLang.value === 'both' ? primary.value : contentLang.value)),
    primary,
    bilingual,
    reload,
  }
  provide(KEY, ctx)
  return ctx
}

export function useCourse(): CourseCtx {
  const c = inject(KEY)
  if (!c) throw new Error('useCourse() outside a course')
  return c
}

export function useCourseOptional(): CourseCtx | null {
  return inject(KEY, null)
}
