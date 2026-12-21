import { describe, expect, it } from 'vitest'
import { daysUntilDate, suggestShortCode } from '../app/lib/courseForm'

describe('courseForm smart defaults', () => {
  it('suggests concise acronyms from multi-word and single-word titles', () => {
    expect(suggestShortCode('Distributed Systems')).toBe('DS')
    expect(suggestShortCode('AI Engineering')).toBe('AE')
    expect(suggestShortCode('Droit et Informatique')).toBe('DI')
    expect(suggestShortCode('Kubernetes')).toBe('KUBERN')
    expect(suggestShortCode('')).toBe('')
    expect(suggestShortCode('   ')).toBe('')
  })

  it('computes relative days until an exam date', () => {
    const today = new Date()
    const fmt = (d: Date) =>
      `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`
    const plus5 = new Date(today.getFullYear(), today.getMonth(), today.getDate() + 5)
    const minus2 = new Date(today.getFullYear(), today.getMonth(), today.getDate() - 2)

    expect(daysUntilDate(fmt(today))).toBe(0)
    expect(daysUntilDate(fmt(plus5))).toBe(5)
    expect(daysUntilDate(fmt(minus2))).toBe(-2)
    expect(daysUntilDate('')).toBeNull()
    expect(daysUntilDate('not-a-date')).toBeNull()
  })
})
