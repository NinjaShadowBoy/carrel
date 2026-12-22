import { describe, expect, it, vi } from 'vitest'
import { createPinia, setActivePinia } from 'pinia'
import { fireEvent, render } from '@testing-library/vue'
import { createI18n } from 'vue-i18n'
import { reactive } from 'vue'
import PracticeRound from '~/components/lesson/PracticeRound.vue'
import { practiceQuestions, type QuizCtx } from '~/components/lesson/quiz'
import type { QuizBlock } from '~/api/types'
import en from '~/i18n/en'
import { useUiStore } from '~/stores/ui'

const quiz = (id: string): QuizBlock => ({ id, prompt: 'Question ' + id, format: 'truefalse', key: true })
const correct = { answer: true, correct: true, at: '2026-01-02' }
const miss = { answer: false, correct: false, at: '2026-01-01' }

describe('quick practice', () => {
  it('orders new questions, misses, then older successes without mutating lesson order', () => {
    const questions = ['a', 'b', 'c', 'd'].map(quiz)
    const result = practiceQuestions(questions, { a: correct, b: miss, d: { ...correct, at: '2026-01-01' } })
    expect(result.map(q => q.id)).toEqual(['c', 'b', 'd', 'a'])
    expect(questions.map(q => q.id)).toEqual(['a', 'b', 'c', 'd'])
  })

  it('omits duplicates and broken questions without dropping false or zero keys', () => {
    const options = ['A', 'B']
    expect(practiceQuestions([
      { ...quiz('a'), key: false }, quiz('a'), { ...quiz('b'), format: 'short' },
      { ...quiz('c'), format: 'multi', options, key: [] },
      { ...quiz('d'), format: 'mcq', options, key: 0 },
      { ...quiz('e'), format: 'mcq', options, key: 2 },
      { ...quiz('f'), format: 'multi', options, key: [0, 1] },
      { ...quiz('g'), format: 'short', model_answer: 'An answer' },
    ], {}).map(q => q.id)).toEqual(['a', 'd', 'f', 'g'])
  })

  it('honors the original Butler opt-out across store instances', () => {
    setActivePinia(createPinia())
    useUiStore().setMascotEnabled(false)
    setActivePinia(createPinia())
    expect(useUiStore().mascotEnabled).toBe(false)
    localStorage.removeItem('carrel.mascot.enabled')
  })

  it('keeps a five-question round stable, hides saved answers and retries only misses before continuing', async () => {
    const scroll = vi.fn()
    Object.defineProperty(HTMLElement.prototype, 'scrollIntoView', { configurable: true, value: scroll })
    const progress: QuizCtx['progress'] = reactive({ a: miss, b: miss, c: miss, d: miss, e: miss, f: miss })
    const save = vi.fn<QuizCtx['save']>((id, answer, ok) => {
      progress[id] = { answer, correct: ok, at: '2026-01-03' }
    })
    const view = render(PracticeRound, {
      props: { course: 'demo', lang: 'en', title: 'Lesson', questions: 'abcdef'.split('').map(quiz), ctx: { progress, save } },
      global: {
        plugins: [createPinia(), createI18n({ legacy: false, locale: 'en', messages: { en } })],
        stubs: {
          UModal: { props: ['open'], template: '<div v-if="open"><slot name="content"/></div>' },
          UButton: { template: '<button><slot/></button>' },
          QuizBlockView: {
            props: ['quiz', 'ctx'],
            data: () => ({ retry: save.mock.calls.length >= 5 }),
            template: `<button v-if="!ctx.progress[quiz.id]" @click="ctx.save(quiz.id, true, quiz.id !== 'c' || retry)">{{ quiz.prompt }}</button>`,
          },
        },
      },
    })
    const click = (text: string) => fireEvent.click(view.getByText(text))
    await click('Start practice')
    expect(view.getByText('Question 1 of 5')).toBeTruthy()
    for (const id of 'abcde') {
      await click('Question ' + id)
      await click(id === 'e' ? 'See results' : 'Continue')
    }
    expect(view.getByText('4 of 5 correct')).toBeTruthy()
    await click('Retry 1 missed question')
    expect(view.getByText('Question 1 of 1')).toBeTruthy()
    expect(view.getByText('Question c')).toBeTruthy()
    expect(save).toHaveBeenCalledTimes(5)
    await click('Question c')
    await click('See results')
    await click('Next round')
    expect(view.getByText('Question f')).toBeTruthy()
    expect(scroll).toHaveBeenCalledTimes(6)
    view.unmount()
    Reflect.deleteProperty(HTMLElement.prototype, 'scrollIntoView')
  })
})
