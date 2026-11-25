import type { QuizBlock, QuizProgress } from '../../api/types'

/** What CarrelMarkdown passes to quiz blocks so they can show and save progress. */
export interface QuizCtx {
  progress: Record<string, QuizProgress>
  save: (id: string, answer: unknown, correct: boolean | null) => void
  /** short answers: ask the tutor to check (creates a lesson-level thread) */
  askCheck?: (q: QuizBlock, answer: string) => void
}

export function isCorrect(q: QuizBlock, answer: unknown): boolean | null {
  switch (q.format) {
    case 'mcq':
      return answer === q.key
    case 'truefalse':
      return answer === q.key
    case 'multi': {
      const key = new Set(Array.isArray(q.key) ? q.key : [])
      const a = new Set(Array.isArray(answer) ? (answer as number[]) : [])
      return key.size === a.size && [...key].every((k) => a.has(k))
    }
    default:
      return null
  }
}
