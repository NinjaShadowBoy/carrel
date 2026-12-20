import { ref } from 'vue'

/**
 * Coordinates unique `view-transition-name` assignment for the single course
 * morphing between a library card (`pages/index.vue`) and the course header
 * (`pages/c/[id].vue`). Keeping the names scoped to one active course id
 * guarantees CSS never encounters duplicate `view-transition-name` values.
 */
const morphCourseId = ref<string | null>(null)

export function setMorphCourse(id: string | null) {
  morphCourseId.value = id
}

export function clearMorphCourse(id?: string) {
  if (!id || morphCourseId.value === id) morphCourseId.value = null
}

export function morphPartStyle(courseId: string | null | undefined, part: 'shell' | 'icon' | 'title') {
  if (!courseId || morphCourseId.value !== courseId) return undefined
  return { viewTransitionName: `course-morph-${part}` } as const
}

export function useCourseMorph() {
  return { morphCourseId, setMorphCourse, clearMorphCourse, morphPartStyle }
}
