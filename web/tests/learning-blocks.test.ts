import { describe, expect, it } from 'vitest'
import { createI18n } from 'vue-i18n'
import { fireEvent, render, within } from '@testing-library/vue'
import { createPinia } from 'pinia'
import { renderCarrel } from '~/lib/markdown'
import { loadMath } from '~/lib/mathAssets'
import { isCorrect, practiceQuestions } from '~/components/lesson/quiz'
import type { QuizBlock } from '~/api/types'
import QuestionText from '~/components/QuestionText.vue'
import ChallengeInput from '~/components/lesson/ChallengeInput.vue'
import AnatomyFigure from '~/components/lesson/AnatomyFigure.vue'
import InlineText from '~/components/ui/InlineText.vue'
import { stacks } from '~/lib/anatomy/stacks'
import { mixer } from '~/lib/anatomy/mixer'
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
const model = {
  title: 'Load', unit: 'jobs', channels: ['A', 'B'],
  steps: [
    { label: 'Start', detail: 'B is idle.', values: [8, 0] },
    { label: 'Balance', detail: 'B takes **half**.', values: [4, 4] },
  ],
}
const block = (name: string, value: unknown) => renderCarrel('```' + name + '\n' + JSON.stringify(value) + '\n```', content).blocks[0]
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

  it('rejects broken models and renders finite geometry for both cameras', () => {
    expect(block('anatomy', model)).toEqual({ type: 'anatomy', data: model })
    for (const values of [[-1, 0], [1], [1, '3']]) {
      expect(block('anatomy', { ...model, steps: [model.steps[0], { ...model.steps[1], values }] }).type).toBe('error')
    }
    for (const overhead of [true, false]) for (let count = 2; count <= 6; count++) {
      const tray = stacks(count, overhead)
      expect(tray.lanes[0].tokens).toHaveLength(12)
      expect(JSON.stringify(tray)).not.toMatch(/NaN|Infinity|undefined/)
      const art = mixer(count, overhead)
      expect(art.lanes).toHaveLength(count)
      expect(JSON.stringify(art)).not.toMatch(/NaN|Infinity|undefined/)
    }
  })

  it('counts tiles, spreads them overhead and compares any two steps', async () => {
    const data = { ...model, view: 'stacks' as const }
    expect(block('anatomy', { ...model, view: 'unknown' }).type).toBe('error')
    for (const n of [1.5, 13]) {
      expect(block('anatomy', { ...data, steps: [model.steps[0], { ...model.steps[1], values: [0, n] }] }).type).toBe('error')
    }
    const view = render(AnatomyFigure, { props: { model: data }, global: global() })
    const counts = () => [...view.container.querySelectorAll('.lane')].map(g => g.querySelectorAll('.paint').length)
    expect(counts()).toEqual([8, 0])
    await fireEvent.click(view.getByLabelText('Next'))
    await fireEvent.click(view.getByText('Pin this step'))
    await fireEvent.click(view.getByText('Top view'))
    expect(counts()).toEqual([4, 4])
    await fireEvent.click(view.getByLabelText('Previous'))
    expect(view.getByText('+4 jobs')).toBeTruthy()
    await fireEvent.click(view.getByText('Unpin'))
    expect(view.queryByText('+4 jobs')).toBeNull()
  })

  it('keeps literal code intact and excludes links and images inside rich labels', async () => {
    const text = '**Run** [open](https://example.com) ![photo](https://example.com/p.jpg)'
    const view = render(InlineText, { props: { text }, global: global() })
    expect((await view.findByText('Run')).tagName).toBe('STRONG')
    expect(view.container.querySelector('a,img')).toBeNull()
    await view.rerender({ text, literal: true })
    expect(view.container.textContent).toBe(text)
  })

  it('moves faders, reports the selected change and switches camera', async () => {
    const view = render(AnatomyFigure, { props: { model }, global: global() })
    const position = () => view.container.querySelector<SVGGElement>('.fader')?.style.transform
    const initial = position()
    await fireEvent.click(view.getByText('B'))
    await fireEvent.click(view.getByLabelText('Next'))
    expect(view.getByText('+4 jobs')).toBeTruthy()
    expect(view.container.querySelector('figcaption .study-text strong')?.textContent).toBe('half')
    expect(position()).not.toBe(initial)
    await fireEvent.click(view.getByText('Top view'))
    expect(view.getByText('Isometric view')).toBeTruthy()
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
