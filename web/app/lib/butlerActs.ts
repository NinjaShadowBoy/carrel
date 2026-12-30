// What Butler can be seen doing, and which of Carrel's jobs each one stands for.
import type { JobType } from '~/api/types'

export type ButlerAct =
  | 'idle' | 'greet' | 'think' | 'search' | 'read' | 'write' | 'sort'
  | 'grade' | 'plan' | 'serve' | 'cheer' | 'comfort' | 'sleep'
  // Between him and the learner: poked, stroked, woken up.
  | 'giggle' | 'pat' | 'wake'

const JOB_ACTS: Record<JobType, ButlerAct> = {
  'course.plan': 'plan',
  'lesson.create': 'write',
  'lesson.translate': 'write',
  'thread.answer': 'think',
  'bank.build': 'write',
  'bank.extend': 'write',
  'exam.grade': 'grade',
  'reference.create': 'write',
  'resources.find': 'search',
  'materials.digest': 'read',
  'materials.classify': 'sort',
  'diagram.redraw': 'write',
  'tools.plantuml': 'serve',
  'tools.d2': 'serve',
  'tools.pdf': 'serve',
}

export function actForJob(type: JobType): ButlerAct {
  return JOB_ACTS[type] ?? 'think'
}

/** The assistant's tools (lib/actions.ts) are named verb first: `search_course`. */
export function actForTool(name: string): ButlerAct {
  if (/^search/.test(name)) return 'search'
  if (/exam|syllabus/.test(name)) return 'plan'
  if (/file_role/.test(name)) return 'sort'
  if (/^(inspect|read)/.test(name)) return 'read'
  if (/^(navigate|ui_|run_)/.test(name)) return 'serve'
  if (/^(create|update|manage|set)/.test(name)) return 'write'
  return 'think'
}
