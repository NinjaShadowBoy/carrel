import type { RouteLocationRaw } from 'vue-router'
import type { Job } from '~/api/types'

export function jobTarget(j: Job): RouteLocationRaw | null {
  const id = j.course
  const p = j.params ?? {}
  switch (j.type) {
    case 'course.plan':
      return { name: 'learn', params: { id } }
    case 'lesson.create': {
      const lid = p.lesson
        ? String(p.lesson)
        : j.result?.changed.map((c) => /^lessons\/([^/]+)\//.exec(c)?.[1]).find(Boolean)
      return lid ? { name: 'lesson', params: { id, lid } } : { name: 'learn', params: { id } }
    }
    case 'lesson.translate':
    case 'thread.answer':
      return p.lesson ? { name: 'lesson', params: { id, lid: String(p.lesson) } } : null
    case 'exam.grade':
      return p.attempt ? { name: 'attempt', params: { id, aid: String(p.attempt) } } : { name: 'practice', params: { id } }
    case 'bank.build':
    case 'bank.extend':
      return { name: 'practice', params: { id } }
    case 'reference.create':
      return { name: 'reference', params: { id } }
    case 'resources.find':
      return { name: 'sources', params: { id } }
  }
  return null
}
