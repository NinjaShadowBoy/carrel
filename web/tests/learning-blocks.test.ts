import { describe, expect, it, vi } from 'vitest'
import { createI18n } from 'vue-i18n'
import { fireEvent, render, waitFor, within } from '@testing-library/vue'
import { createPinia } from 'pinia'
import { renderCarrel } from '~/lib/markdown'
import { loadMath } from '~/lib/mathAssets'
import { isCorrect, practiceQuestions } from '~/components/lesson/quiz'
import type { QuizBlock } from '~/api/types'
import QuestionText from '~/components/QuestionText.vue'
import ChallengeInput from '~/components/lesson/ChallengeInput.vue'
import AleraFigure from '~/components/lesson/AleraFigure.vue'
import InlineText from '~/components/ui/InlineText.vue'
import en from '~/i18n/en'

const global = () => ({
  plugins: [createPinia(), createI18n({ legacy: false, locale: 'en', messages: { en } })],
  stubs: {
    UButton: { template: '<button><slot/></button>' },
    UBadge: true,
    UIcon: true,
    USlider: { props: ['modelValue'], template: '<input type="range" :value="modelValue" @input="$emit(\'update:modelValue\', Number($event.target.value))" />' },
  },
})
const content = { course: 'test', alertLabel: () => 'Note' }
const fenced = (name: string, body: string) => renderCarrel('```' + name + '\n' + body + '\n```', content).blocks[0]
const block = (name: string, value: unknown) => fenced(name, JSON.stringify(value))
const order: QuizBlock = { id: 'a', format: 'order', prompt: 'Order', options: ['send', 'build'], key: [1, 0] }
const match: QuizBlock = { ...order, id: 'b', format: 'match', terms: ['first', 'second'] }
const estimate: QuizBlock = { id: 'c', format: 'estimate', prompt: 'Guess', min: -5, max: 5, key: 0, tolerance: 1 }

describe('interactive lesson blocks', () => {
  it('validates keys before practice and grades positional answers and inclusive ranges', () => {
    const bad: QuizBlock[] = [
      { ...order, key: [1, 1] }, { ...match, terms: ['one'] }, { ...match, key: [1, -1] },
      { ...estimate, tolerance: -1 }, { ...estimate, key: 6 }, { ...estimate, max: -5 },
    ]
    expect(practiceQuestions([...bad, order, match, estimate], {})).toEqual([order, match, estimate])
    for (const q of bad) expect(block('quiz', q).type).toBe('error')
    for (const q of [order, match]) {
      expect(isCorrect(q, [0, 1])).toBe(false)
      expect(isCorrect(q, [1, 0])).toBe(true)
      expect(isCorrect(q, [1])).toBe(false)
    }
    for (const value of [-1, 0, 1]) expect(isCorrect(estimate, value)).toBe(true)
    for (const value of [-2, 0.1, '1', null]) expect(isCorrect(estimate, value)).toBe(false)
  })

  it('builds unique pairs, supports swapping, then shows the saved corrections', async () => {
    const view = render(ChallengeInput, { props: { quiz: match, answer: null, answered: false }, global: global() })
    const pool = within(view.container.querySelector<HTMLElement>('.pool')!)
    const check = view.getByText('Check') as HTMLButtonElement
    expect(check.disabled).toBe(true)
    await fireEvent.click(pool.getByText('send'))
    await fireEvent.click(pool.getByText('build'))
    await fireEvent.click(pool.getByText('build'))
    await fireEvent.click(check)
    expect(view.emitted('check')).toEqual([[[1, 0]]])
    await view.rerender({ answered: true, answer: [0, 1] })
    expect(view.container.querySelectorAll('.miss')).toHaveLength(2)
    expect(view.queryByText('Check')).toBeNull()
  })

  it('submits the chosen order and slider value', async () => {
    const view = render(ChallengeInput, { props: { quiz: order, answer: null, answered: false }, global: global() })
    await fireEvent.click(view.getAllByLabelText(en.exam.moveDown)[0])
    await fireEvent.click(view.getByText('Check'))
    expect(view.emitted('check')).toEqual([[[1, 0]]])
    view.unmount()
    const dial = render(ChallengeInput, { props: { quiz: estimate, answer: null, answered: false }, global: global() })
    await fireEvent.update(dial.getByRole('slider'), '1')
    await fireEvent.click(dial.getByText('Check'))
    expect(dial.emitted('check')).toEqual([[1]])
  })

  it('passes alera text through and rejects an empty block', () => {
    const source = 'sequenceDiagram\n  A->>B: {not JSON}'
    expect(fenced('alera', source)).toEqual({ type: 'alera', data: { source: source + '\n' } })
    expect(fenced('alera', '  ').type).toBe('error')
  })

  it('draws in a sandboxed frame and answers only that frame', async () => {
    vi.stubGlobal('fetch', vi.fn(async () => new Response('<p>frame</p>')))
    const view = render(AleraFigure, { props: { source: 'flowchart LR\n  a --> b' }, global: global() })
    const frame = await waitFor(() => {
      const found = view.container.querySelector('iframe')
      expect(found).toBeTruthy()
      return found!
    })
    expect(frame.getAttribute('sandbox')).not.toContain('allow-same-origin')
    const send = vi.spyOn(frame.contentWindow!, 'postMessage')
    const ready = (from: Window | null) => window.dispatchEvent(new MessageEvent('message', { data: { type: 'alera:ready' }, source: from }))
    ready(window)
    expect(send).not.toHaveBeenCalled()
    ready(frame.contentWindow)
    expect(send).toHaveBeenCalledWith({ type: 'alera:draw', source: 'flowchart LR\n  a --> b', dark: false }, '*')
    vi.unstubAllGlobals()
  })

  it('keeps literal code intact and excludes links and images inside rich labels', async () => {
    const text = '**Run** [open](https://example.com) ![photo](https://example.com/p.jpg)'
    const view = render(InlineText, { props: { text }, global: global() })
    expect((await view.findByText('Run')).tagName).toBe('STRONG')
    expect(view.container.querySelector('a,img')).toBeNull()
    await view.rerender({ text, literal: true })
    expect(view.container.textContent).toBe(text)
  })

  it('renders bilingual block content, math and code without nested controls or active study links', async () => {
    await loadMath()
    const text = {
      en: '**Predict** $x^2$\n\n| x | y |\n|---|---|\n|2|4|\n\n```py\nprint(2)\n```\n\n[hint](source:a.pdf) ![x](https://example.com/x.png)',
      fr: 'Prévoir `x`\n\n```quiz\n{}\n```',
    }
    const view = render(QuestionText, { props: { t: text, both: true }, global: global() })
    expect(view.container.querySelectorAll('.version')).toHaveLength(2)
    expect(view.container.querySelector('table td')?.textContent).toBe('2')
    expect(view.container.querySelector('pre code')?.textContent?.trim()).toBe('print(2)')
    expect(view.container.querySelector('.katex')).toBeTruthy()
    expect(view.container.querySelector('a, img, button, [data-carrel-block]')).toBeNull()
  })
})
