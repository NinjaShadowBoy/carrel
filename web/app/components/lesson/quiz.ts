import type { QuizBlock, QuizProgress } from '../../api/types'

/** What CarrelMarkdown passes to quiz blocks so they can show and save progress. */
export interface QuizCtx {
  progress: Record<string, QuizProgress>
  save: (id: string, answer: unknown, correct: boolean | null) => void
  /** short answers: ask the tutor to check (creates a lesson-level thread) */
  askCheck?: (q: QuizBlock, answer: string) => void
}

export function validChallenge(q: QuizBlock): boolean {
  if (q.format === 'estimate') {
    const { min, max, key, tolerance = 0 } = q
    return typeof key === 'number' && min != null && max != null
      && [min, max, key, tolerance].every(Number.isSafeInteger)
      && min < max && min <= key && key <= max && tolerance >= 0 && tolerance < max - min
  }
  const texts = (v: unknown): v is string[] =>
    Array.isArray(v) && v.every(x => typeof x === 'string' && x.trim().length > 0)
  if (!texts(q.options)) return false
  const n = q.options.length
  return n >= 2 && n <= 8 && Array.isArray(q.key) && q.key.length === n
    && new Set(q.key).size === n && q.key.every(i => Number.isInteger(i) && i >= 0 && i < n)
    && (q.format === 'order' || (q.format === 'match' && texts(q.terms) && q.terms.length === n))
}

export function isCorrect(q: QuizBlock, answer: unknown): boolean | null {
  switch (q.format) {
    case 'match':
    case 'order':
      return validChallenge(q) && Array.isArray(answer) && Array.isArray(q.key)
        && q.key.length === answer.length && q.key.every((k, i) => answer[i] === k)
    case 'estimate':
      return validChallenge(q) && typeof q.key === 'number' && Number.isSafeInteger(answer)
        && typeof answer === 'number' && answer >= q.min! && answer <= q.max!
        && Math.abs(answer - q.key) <= (q.tolerance ?? 0)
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

/** One pass through the lesson, with unanswered questions first, then misses.
 * Ignore broken or duplicate blocks so every step has a way forward. */
export function practiceQuestions(questions: QuizBlock[], progress: QuizCtx['progress']) {
  const seen = new Set<string>()
  const eligible = questions.filter(q => {
    if (!q.id.trim() || !q.prompt.trim() || seen.has(q.id)) return false
    const option = (n: unknown) => typeof n === 'number' && Number.isInteger(n) && n >= 0 && n < (q.options?.length ?? 0)
    if (['order', 'match', 'estimate'].includes(q.format)) {
      if (!validChallenge(q)) return false
    } else if (q.format === 'short') {
      if (typeof q.model_answer !== 'string' || !q.model_answer.trim()) return false
    } else if (q.format === 'truefalse') {
      if (typeof q.key !== 'boolean') return false
    } else {
      if (!Array.isArray(q.options) || !q.options.length || !q.options.every(o => typeof o === 'string')) return false
      if (q.format === 'mcq') {
        if (!option(q.key)) return false
      } else if (q.format !== 'multi' || !Array.isArray(q.key) || !q.key.length || !q.key.every(option)) {
        return false
      }
    }
    seen.add(q.id)
    return true
  })
  const rank = (q: QuizBlock) => !progress[q.id] ? 0 : progress[q.id]?.correct ? 2 : 1
  return eligible.sort((a, b) => rank(a) - rank(b) || (progress[a.id]?.at ?? '').localeCompare(progress[b.id]?.at ?? ''))
}
