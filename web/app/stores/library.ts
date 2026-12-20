import { defineStore } from 'pinia'
import { ref, shallowRef } from 'vue'
import { api } from '~/api/client'
import type { CourseCard, CourseDetail } from '~/api/types'

export const useLibraryStore = defineStore('library', () => {
  const cards = shallowRef<CourseCard[]>([])
  const loaded = ref(false)
  const error = ref<string | null>(null)

  async function loadCourses() {
    try {
      cards.value = await api.courses()
      error.value = null
    } catch (e) {
      error.value = e instanceof Error ? e.message : String(e)
    } finally {
      loaded.value = true
    }
    return cards.value
  }

  function rememberCourse(c: CourseDetail) {
    const i = cards.value.findIndex((x) => x.id === c.id)
    const card = { ...c } as CourseCard
    if (i >= 0) {
      const next = cards.value.slice()
      next[i] = card
      cards.value = next
    } else {
      cards.value = [...cards.value, card]
    }
  }

  function courseColor(id: string): string | undefined {
    return cards.value.find((c) => c.id === id)?.color
  }

  function courseShort(id: string): string {
    const c = cards.value.find((x) => x.id === id)
    return c?.short || c?.title || id
  }

  function reset() {
    cards.value = []
    loaded.value = false
    error.value = null
  }

  return {
    cards,
    loaded,
    error,
    loadCourses,
    rememberCourse,
    courseColor,
    courseShort,
    reset,
  }
})

export const library = {
  get cards() { return useLibraryStore().cards },
  set cards(v: CourseCard[]) { useLibraryStore().cards = v },
  get loaded() { return useLibraryStore().loaded },
  set loaded(v: boolean) { useLibraryStore().loaded = v },
  get error() { return useLibraryStore().error },
  set error(v: string | null) { useLibraryStore().error = v },
}

export const loadCourses = () => useLibraryStore().loadCourses()
export const rememberCourse = (c: CourseDetail) => useLibraryStore().rememberCourse(c)
export const courseColor = (id: string) => useLibraryStore().courseColor(id)
export const courseShort = (id: string) => useLibraryStore().courseShort(id)
