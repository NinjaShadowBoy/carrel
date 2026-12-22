// #slice rewards
import { cue } from '~/lib/rewards/audio'
import { useUiStore } from '~/stores/ui'
// #end rewards
import { computed, type Ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { api } from '~/api/client'
import type { LessonDetail } from '~/api/types'
import type { QuizCtx } from '~/components/lesson/quiz'
import { reportError } from '~/stores/toasts'

export function useLessonQuizzes(
  course: Ref<string>, lesson: Ref<string>, detail: Ref<LessonDetail | null>,
  askCheck: NonNullable<QuizCtx['askCheck']>,
) {
  const { t } = useI18n()
  // Keep rapid retries in order. A full progress snapshot from an earlier
  // request must never replace a newer answer or a different lesson's data.
  let pending = Promise.resolve()
  const quizCtx: QuizCtx = {
    get progress() { return detail.value?.progress.quiz ?? {} },
    askCheck,
    save(id, answer, correct) {
      if (!detail.value) return
      // #slice rewards
      if (correct !== null) cue(correct ? 'correct' : 'retry')
      // #end rewards
      const cid = course.value
      const lid = lesson.value
      const progress = detail.value.progress.quiz
      progress[id] = { answer, correct, at: new Date().toISOString() }
      const optimistic = progress[id]
      pending = pending.then(async () => {
        try {
          const saved = await api.saveProgress(cid, lid, { quiz: { [id]: { answer, correct } } })
          // #slice rewards
          useUiStore().studyRevision++
          // #end rewards
          if (progress[id] === optimistic && saved.quiz[id]) progress[id] = saved.quiz[id]
        } catch (e) {
          reportError(e, t('lesson.saveFailed'))
        }
      })
    },
  }
  const quizStats = computed(() => {
    const q = Object.values(quizCtx.progress)
    return { n: q.length, ok: q.filter(x => x.correct === true).length }
  })
  return { quizCtx, quizStats }
}
