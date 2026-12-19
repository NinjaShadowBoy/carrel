import type { AttemptItem, AttemptLang, Confidence, ExamFormat, ItemAnswer, Lang } from '../../api/types'

export const LETTERS = 'ABCDEFGH'
export const CLOSED: ExamFormat[] = ['mcq', 'multi', 'pick_false', 'justify_options', 'order', 'label_diagram', 'hotspot', 'code_trace', 'parsons']
export const CONFIDENCE: Confidence[] = ['sure', 'unsure', 'guess']

/** Props for <Tx> from an attempt's display language. */
export function txProps(lang: AttemptLang | undefined): { lang?: Lang; both?: boolean } {
  if (lang === 'both') return { both: true }
  if (lang === 'fr' || lang === 'en') return { lang }
  return {}
}

/** v1 isDone: answer chosen (closed formats), text written (if expected) and confidence set. */
export function isAnswered(it: AttemptItem, x: ItemAnswer | undefined): boolean {
  const a = x ?? {}
  let hasChoice = true
  if (it.q.format === 'label_diagram') {
    const expected = it.q.diagram?.mask?.length ?? 0
    hasChoice =
      expected > 0 &&
      Array.isArray(a.choice) &&
      a.choice.length === expected &&
      a.choice.every((e) => typeof e === 'number' && !Number.isNaN(e))
  } else if (it.q.format === 'hotspot') {
    hasChoice = typeof a.choice === 'string' && a.choice.length > 0
  } else if (it.q.format === 'code_trace') {
    hasChoice = typeof a.choice === 'string' && a.choice.trim().length > 0
  } else if (it.q.format === 'parsons') {
    hasChoice = Array.isArray(a.choice) && a.choice.length > 0
  } else if (CLOSED.includes(it.q.format)) {
    hasChoice = a.choice != null && !(Array.isArray(a.choice) && a.choice.some((e) => e === null))
  } else if (it.q.format === 'code_write') {
    const txt = (a.text ?? '').trim()
    const starter = (it.q.starter_code ?? '').trim()
    return txt.length > 0 && txt !== starter && !!a.confidence
  }
  const hasText = !it.q.has_text || (a.text ?? '').trim().length > 0
  return hasChoice && hasText && !!a.confidence
}

/** v1 review: done = not pending and closed part auto-graded. */
export function itemDone(it: AttemptItem): boolean {
  if (it.grading?.status === 'pending') return false
  if (it.auto === null && CLOSED.includes(it.q.format) && it.q.choice_points) return false
  return true
}

export function itemRatio(it: AttemptItem): number {
  return it.points ? ((it.auto?.pts ?? 0) + (it.grading?.pts ?? 0)) / it.points : 0
}

/** Does the question expect a written answer? Public view has has_text; reviews have the rubric. */
export function hasText(it: AttemptItem): boolean {
  return it.q.has_text ?? !!it.q.rubric?.length
}
