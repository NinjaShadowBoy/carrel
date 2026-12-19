// Zero-token deterministic proactive objective engine & context snapshot builder.
// Makes zero network or LLM calls on page load.
import type { AppInfo, CourseCard, ExamSummary, Job } from '~/api/types'
import { daysUntil } from './format'
import type { EffectiveScope } from './actions'

export type ProactiveChipKind = 'exam' | 'due' | 'grade' | 'failed' | 'materials' | 'lesson'

export interface ProactiveChip {
  id: string
  kind: ProactiveChipKind
  priority: number
  label: string
  prompt: string
  courseId?: string
  icon: string
}

export interface ProactiveInput {
  courses: CourseCard[]
  jobs: Job[]
  activeCourseId?: string | null
  examSummaries?: Record<string, ExamSummary>
  lang?: 'en' | 'fr'
}

export interface ContextSnapshotInput {
  routeName: string
  activeCourseId?: string | null
  deviceScope: EffectiveScope
  info: AppInfo | null
  courses: CourseCard[]
  jobs: Job[]
}

/** Deterministic ranking of top 3-4 actionable chips from live Pinia store state. */
export function buildProactiveChips(input: ProactiveInput, limit = 4): ProactiveChip[] {
  const fr = input.lang === 'fr'
  const chips: ProactiveChip[] = []

  // 1. Failed jobs (urgent operational signal)
  const failed = input.jobs.filter((j) => j.status === 'failed')
  if (failed.length) {
    const first = failed[0]!
    chips.push({
      id: `failed:${first.id}`,
      kind: 'failed',
      priority: 95,
      label: fr
        ? `${failed.length} tâche(s) en échec`
        : `${failed.length} failed job${failed.length > 1 ? 's' : ''}`,
      prompt: fr
        ? `Inspecte les tâches en échec et explique comment reprendre "${first.title}".`
        : `Inspect my failed jobs and explain how to recover "${first.title}".`,
      courseId: first.course || undefined,
      icon: 'i-lucide-triangle-alert',
    })
  }

  // 2. Submitted ungraded attempts across loaded exam summaries
  if (input.examSummaries) {
    for (const [cid, sum] of Object.entries(input.examSummaries)) {
      const course = input.courses.find((c) => c.id === cid)
      if (course?.restricted) continue
      const ungraded = sum.attempts.filter((a) => a.status === 'submitted')
      if (ungraded.length) {
        chips.push({
          id: `grade:${cid}:${ungraded[0]!.id}`,
          kind: 'grade',
          priority: 90,
          label: fr
            ? `Corriger ${ungraded.length} copie(s) · ${course?.short || cid}`
            : `Grade ${ungraded.length} attempt${ungraded.length > 1 ? 's' : ''} · ${course?.short || cid}`,
          prompt: fr
            ? `Propose la correction de ma copie soumise pour le cours ${cid}.`
            : `Propose grading my submitted exam attempt for course ${cid}.`,
          courseId: cid,
          icon: 'i-lucide-check-square',
        })
      }
    }
  }

  // 3. Exam urgency + due concepts
  const upcoming = [...input.courses]
    .filter((c) => c.exam_date)
    .map((c) => ({ c, days: daysUntil(c.exam_date!) }))
    .filter((x) => x.days !== null && x.days >= 0 && x.days <= 14)
    .sort((a, b) => a.days! - b.days!)

  if (upcoming.length) {
    const { c, days } = upcoming[0]!
    const activeBoost = c.id === input.activeCourseId ? 5 : 0
    chips.push({
      id: `exam:${c.id}`,
      kind: 'exam',
      priority: 82 + activeBoost + (days! <= 3 ? 6 : 0),
      label: fr
        ? `Examen ${c.short || c.title} dans ${days} j`
        : `${c.short || c.title} exam in ${days}d`,
      prompt: fr
        ? `Prépare un plan de révision ciblé pour mon examen ${c.id} (J-${days}).`
        : `Prepare a focused review plan for my ${c.id} exam (${days} days left).`,
      courseId: c.id,
      icon: 'i-lucide-calendar-clock',
    })
  }

  const totalDue = input.courses.reduce((sum, c) => sum + (c.stats?.due ?? 0), 0)
  if (totalDue > 0) {
    const topDue = [...input.courses].sort((a, b) => (b.stats?.due ?? 0) - (a.stats?.due ?? 0))[0]
    chips.push({
      id: `due:${topDue?.id ?? 'all'}`,
      kind: 'due',
      priority: 76,
      label: fr
        ? `${totalDue} concept(s) à revoir`
        : `${totalDue} concept${totalDue > 1 ? 's' : ''} due`,
      prompt: topDue
        ? fr
          ? `Lance un sprint de révision sur les notions à revoir dans ${topDue.id}.`
          : `Propose a quick review sprint for the due concepts in ${topDue.id}.`
        : fr
          ? 'Quels concepts dois-je revoir en priorité aujourd’hui ?'
          : 'Which concepts should I review first today?',
      courseId: topDue?.id,
      icon: 'i-lucide-zap',
    })
  }

  // 4. New/undigested materials — STRICTLY excluded on restricted courses!
  const withNew = input.courses.filter((c) => !c.restricted && (c.new_materials ?? 0) > 0)
  if (withNew.length) {
    const c = withNew[0]!
    chips.push({
      id: `materials:${c.id}`,
      kind: 'materials',
      priority: 64 + (c.id === input.activeCourseId ? 6 : 0),
      label: fr
        ? `${c.new_materials} nouveau(x) fichier(s) · ${c.short || c.title}`
        : `${c.new_materials} new file${c.new_materials! > 1 ? 's' : ''} · ${c.short || c.title}`,
      prompt: fr
        ? `Prépare les digests et propose la mise à jour du plan pour ${c.id}.`
        : `Prepare digests and propose updating the syllabus for ${c.id}.`,
      courseId: c.id,
      icon: 'i-lucide-file-plus',
    })
  }

  // 5. Next planned lesson
  const nextCandidate =
    input.courses.find((c) => c.id === input.activeCourseId && !c.restricted && c.next_lesson) ??
    input.courses.find((c) => !c.restricted && c.next_lesson)
  if (nextCandidate?.next_lesson) {
    chips.push({
      id: `lesson:${nextCandidate.id}:${nextCandidate.next_lesson.id}`,
      kind: 'lesson',
      priority: 52,
      label: fr
        ? `Prochaine leçon · ${nextCandidate.short || nextCandidate.title}`
        : `Next lesson · ${nextCandidate.short || nextCandidate.title}`,
      prompt: fr
        ? `Ouvre ou génère la prochaine leçon de ${nextCandidate.id}.`
        : `Open or propose writing the next lesson for ${nextCandidate.id}.`,
      courseId: nextCandidate.id,
      icon: 'i-lucide-book-open',
    })
  }

  return chips.sort((a, b) => b.priority - a.priority).slice(0, Math.max(0, limit))
}

/** Compact JSON snapshot sent as `<carrel_context>`. Redacts restricted courses completely. */
export function buildContextSnapshot(input: ContextSnapshotInput): Record<string, unknown> {
  const serializeCourse = (c: CourseCard): Record<string, unknown> => {
    if (c.restricted) {
      return { id: c.id, restricted: true }
    }
    return {
      id: c.id,
      title: c.title,
      short: c.short,
      restricted: false,
      exam_date: c.exam_date ?? null,
      due: c.stats?.due ?? 0,
      lessons_done: c.stats?.lessons_done ?? 0,
      lessons_planned: c.stats?.lessons_planned ?? 0,
      mastery: c.stats?.mastery ?? 0,
      last_score: c.stats?.last_score ?? null,
      new_materials: c.new_materials ?? 0,
      running_jobs: c.running_jobs ?? 0,
      next_lesson: c.next_lesson?.id ?? null,
    }
  }

  const active = input.activeCourseId
    ? input.courses.find((c) => c.id === input.activeCourseId) ?? null
    : null
  const others = input.courses
    .filter((c) => c.id !== input.activeCourseId)
    .map(serializeCourse)

  const settings = input.info?.settings
  return {
    route: input.routeName,
    device_scope: input.deviceScope,
    settings: settings
      ? {
          ui_lang: settings.ui_lang,
          theme: settings.theme,
          provider: settings.provider,
          model: settings.model,
          auto_grade: settings.auto_grade,
        }
      : null,
    active_course: active ? serializeCourse(active) : null,
    other_courses: others,
    jobs: input.jobs.slice(0, 8).map((j) => ({
      id: j.id,
      type: j.type,
      course: j.course,
      status: j.status,
    })),
    providers: (input.info?.providers ?? []).map((p) => ({
      id: p.id,
      available: p.available,
    })),
  }
}
