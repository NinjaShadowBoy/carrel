import { afterEach, describe, expect, it, vi } from 'vitest'
import { createPinia, setActivePinia } from 'pinia'
import { fireEvent, render } from '@testing-library/vue'
import { createI18n } from 'vue-i18n'
import { nextTick } from 'vue'
import { useUiStore } from '~/stores/ui'
import { api } from '~/api/client'
import type { Attempt } from '~/api/types'
import ExamRunner from '~/components/exam/ExamRunner.vue'
import en from '~/i18n/en'

vi.mock('vue-router', () => ({ onBeforeRouteLeave: vi.fn() }))
vi.mock('~/stores/course', () => ({ useCourseOptional: () => null, useCourse: () => ({ id: { value: 'sample' } }) }))

describe('study interface', () => {
  afterEach(() => {
    localStorage.removeItem('carrel.dashboard.view')
    localStorage.removeItem('carrel-exam-draft-sample-qa')
    vi.restoreAllMocks()
  })

  it('restores list view and ignores an unknown stored layout', async () => {
    localStorage.setItem('carrel.dashboard.view', '"obsolete"')
    setActivePinia(createPinia())
    expect(useUiStore().dashboardView).toBe('grid')
    useUiStore().dashboardView = 'list'
    await nextTick()
    setActivePinia(createPinia())
    expect(useUiStore().dashboardView).toBe('list')
  })

  it('keeps selection and confidence while replacing each exam sheet in one render', async () => {
    const attempt: Attempt = {
      id: 'qa', course: 'sample', mode: 'screen', kind: 'sprint', status: 'in_progress',
      created: '2026-01-01', started: '2026-01-01', finished: null, limit_min: 5, bank_version: 1, lang: 'en',
      items: [{
        n: 1, concept: 'time', concept_title: 'Time', topic: 'cpu', variant: 'v1', points: 1,
        sources: [], answer: null, auto: null, grading: null,
        q: { id: 'q1', format: 'mcq', prompt: 'Choose a **unit** of time', options: ['Second', 'Hertz'] },
      }],
    }
    attempt.items.push({
      ...attempt.items[0]!, n: 2,
      q: { id: 'q2', format: 'mcq', prompt: 'Choose a frequency', options: ['Hertz', 'Second'] },
    })
    const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {})
    vi.spyOn(api, 'updateAttemptDraft').mockResolvedValue(attempt)
    const view = render(ExamRunner, {
      props: { attempt },
      global: {
        plugins: [createPinia(), createI18n({ legacy: false, locale: 'en', messages: { en } })],
        stubs: {
          transition: false, ExamTimer: true, DiagramFigure: true, UBadge: true, UAlert: true, UIcon: true, UButton: true,
          QuestionInputs: {
            props: ['answer'],
            template: '<button @click="answer.choice = 0">{{ answer.choice === 0 ? "Selected" : "Choose" }}</button>',
          },
          CarrelSegmented: { template: `<button @click="$emit('update:modelValue', 'sure')">Sure</button>` },
        },
      },
    })
    expect(view.container.querySelector('.prompt strong')?.textContent).toBe('unit')
    await fireEvent.click(view.getByText('Choose'))
    expect(view.getByText('Selected')).toBeTruthy()
    expect(view.getByText('0 of 2 answered')).toBeTruthy()
    await fireEvent.click(view.getByText('Sure'))
    expect(view.getByText('1 of 2 answered')).toBeTruthy()
    const jump = async (n: number) => {
      await fireEvent.click(view.container.querySelectorAll('.qnav button')[n - 1]!)
      await nextTick()
      expect(view.container.querySelectorAll('article.q')).toHaveLength(1)
      expect(document.activeElement?.id).toBe('qh-' + n)
      expect(scroll).toHaveBeenLastCalledWith({ top: 0, behavior: 'instant' })
    }
    await jump(2)
    expect(view.queryByText('Selected')).toBeNull()
    await jump(1)
    expect(view.getByText('Selected')).toBeTruthy()
    expect(view.getByText('1 of 2 answered')).toBeTruthy()
    view.unmount()
  })
})
