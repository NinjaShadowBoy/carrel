import { beforeEach, describe, expect, it, vi } from 'vitest'
import { createPinia, setActivePinia } from 'pinia'
import { fireEvent, render, waitFor } from '@testing-library/vue'
import { defineComponent } from 'vue'
import QuestionInputs from '~/components/exam/QuestionInputs.vue'
import ItemReview from '~/components/exam/ItemReview.vue'
import { useAppStore } from '~/stores/app'
import { ApiError } from '~/api/client'
import { i18n } from '~/i18n'
import type { AppInfo, AttemptItem, ExecResult, Question } from '~/api/types'

const runExamCodeMock = vi.fn<
  (courseId: string, attemptId: string, item: number, code: string) => Promise<ExecResult>
>()

vi.mock('~/api/client', async (importOriginal) => {
  const actual = await importOriginal<typeof import('~/api/client')>()
  return {
    ...actual,
    api: {
      ...actual.api,
      runExamCode: (courseId: string, attemptId: string, item: number, code: string) =>
        runExamCodeMock(courseId, attemptId, item, code),
    },
  }
})

const stubs = {
  UButton: defineComponent({
    props: ['disabled', 'loading', 'type', 'icon', 'size', 'color', 'variant', 'to'],
    emits: ['click'],
    template:
      '<a v-if="to" :href="to"><slot /></a><button v-else :type="type || \'button\'" :disabled="disabled || loading" @click="$emit(\'click\', $event)"><slot /></button>',
  }),
  UBadge: defineComponent({
    props: ['color', 'variant', 'size'],
    template: '<span class="u-badge"><slot /></span>',
  }),
  UAlert: defineComponent({
    props: ['color', 'icon', 'title', 'description'],
    template: '<div class="u-alert" role="alert"><strong>{{ title }}</strong><span>{{ description }}</span></div>',
  }),
  UIcon: defineComponent({
    props: ['name'],
    template: '<span class="u-icon" :data-icon="name" />',
  }),
  UTextarea: defineComponent({
    props: ['id', 'modelValue', 'readonly', 'placeholder'],
    emits: ['update:modelValue'],
    template:
      '<textarea :id="id" :value="modelValue" :readonly="readonly" :placeholder="placeholder" @input="$emit(\'update:modelValue\', $event.target.value)" />',
  }),
  CodeEditor: defineComponent({
    props: ['id', 'modelValue', 'language', 'filename', 'starterCode', 'minRows', 'placeholder', 'readonly'],
    emits: ['update:modelValue'],
    template: '<div class="stub-code-editor"><pre>{{ modelValue }}</pre></div>',
  }),
  Disclosure: defineComponent({
    props: ['label', 'open', 'tone', 'block'],
    template: '<details :open="open"><summary><slot name="label">{{ label }}</slot></summary><slot /></details>',
  }),
  Tx: defineComponent({
    props: ['t', 'lang', 'both', 'noTag'],
    template: '<span>{{ typeof t === "string" ? t : (t?.en || t?.fr || "") }}</span>',
  }),
  DiagramFigure: true,
  PolishButton: true,
  URadioGroup: true,
  UCheckbox: true,
}

function makeAppInfo(overrides?: {
  practical_runner_enabled?: boolean
  available?: boolean
  paired?: boolean
}): AppInfo {
  return {
    version: '0.2.0',
    library: { path: '/lib', name: 'Studies' },
    recent_libraries: [],
    settings: {
      ui_lang: 'en',
      theme: 'light',
      provider: 'claude',
      model: '',
      auto_grade: true,
      max_parallel_jobs: 2,
      practical_runner_enabled: overrides?.practical_runner_enabled ?? false,
    },
    providers: [],
    tools: {
      d2: { installed: true },
      pdf: { installed: true },
      sandbox: {
        available: overrides?.available ?? true,
        runtime: 'podman',
        daemon_running: overrides?.available ?? true,
        cached_presets: ['python'],
        presets: ['python', 'sql', 'c-gcc', 'rust', 'java-jdk', 'elixir'],
      },
    },
    device: overrides?.paired
      ? {
          id: 'dev-1',
          name: 'Phone',
          scope: 'study',
          created: '2026-12-01T00:00:00Z',
          last_seen: '2026-12-01T00:00:00Z',
        }
      : undefined,
  }
}

function makeQuestion(env?: string): Question {
  return {
    id: 'q1',
    format: 'code_write',
    prompt: 'Write a function add(a, b).',
    language: 'python',
    filename: 'sol.py',
    starter_code: 'def add(a, b):\n    pass\n',
    env,
    has_text: true,
  }
}

describe('QuestionInputs sample-test runner', () => {
  beforeEach(() => {
    setActivePinia(createPinia())
    runExamCodeMock.mockReset()
  })

  it('hides Run sample tests when practical_runner_enabled is false', () => {
    useAppStore().info = makeAppInfo({ practical_runner_enabled: false, available: true })
    const { queryByText } = render(QuestionInputs, {
      props: {
        q: makeQuestion('python'),
        answer: { text: 'def add(a, b): return a + b' },
        n: 1,
        courseId: 'AR',
        attemptId: 'att-1',
      },
      global: { plugins: [i18n], stubs },
    })
    expect(queryByText('Run sample tests')).toBeNull()
  })

  it('hides Run sample tests on a paired phone device', () => {
    useAppStore().info = makeAppInfo({ practical_runner_enabled: true, available: true, paired: true })
    const { queryByText } = render(QuestionInputs, {
      props: {
        q: makeQuestion('python'),
        answer: { text: 'def add(a, b): return a + b' },
        n: 1,
        courseId: 'AR',
        attemptId: 'att-1',
      },
      global: { plugins: [i18n], stubs },
    })
    expect(queryByText('Run sample tests')).toBeNull()
  })

  it('hides Run sample tests when sandbox is unavailable or question has no env', () => {
    useAppStore().info = makeAppInfo({ practical_runner_enabled: true, available: false })
    const unavail = render(QuestionInputs, {
      props: {
        q: makeQuestion('python'),
        answer: { text: 'def add(a, b): return a + b' },
        n: 1,
        courseId: 'AR',
        attemptId: 'att-1',
      },
      global: { plugins: [i18n], stubs },
    })
    expect(unavail.queryByText('Run sample tests')).toBeNull()

    useAppStore().info = makeAppInfo({ practical_runner_enabled: true, available: true })
    const noEnv = render(QuestionInputs, {
      props: {
        q: makeQuestion(undefined),
        answer: { text: 'def add(a, b): return a + b' },
        n: 1,
        courseId: 'AR',
        attemptId: 'att-1',
      },
      global: { plugins: [i18n], stubs },
    })
    expect(noEnv.queryByText('Run sample tests')).toBeNull()
  })

  it('runs sample tests and renders pass/fail cases with duration and diff', async () => {
    useAppStore().info = makeAppInfo({ practical_runner_enabled: true, available: true })
    runExamCodeMock.mockResolvedValueOnce({
      preset: 'python',
      status: 'ok',
      duration_ms: 142,
      cases: [
        { name: 'test_positive', passed: true, weight: 1 },
        { name: 'test_negative', passed: false, expected: '-3', actual: '3', weight: 1 },
      ],
    })

    const { getByText } = render(QuestionInputs, {
      props: {
        q: makeQuestion('python'),
        answer: { text: 'def add(a, b): return abs(a + b)' },
        n: 2,
        courseId: 'AR',
        attemptId: 'att-9',
      },
      global: { plugins: [i18n], stubs },
    })

    await fireEvent.click(getByText('Run sample tests'))

    await waitFor(() =>
      expect(runExamCodeMock).toHaveBeenCalledWith('AR', 'att-9', 2, 'def add(a, b): return abs(a + b)'),
    )
    expect(getByText('Sample test results')).toBeTruthy()
    expect(getByText('1/2 passed')).toBeTruthy()
    expect(getByText('142 ms')).toBeTruthy()
    expect(getByText('test_positive')).toBeTruthy()
    expect(getByText('test_negative')).toBeTruthy()
    expect(getByText('-3')).toBeTruthy()
    expect(getByText('3')).toBeTruthy()
  })

  it('renders compile_stderr on compile_error', async () => {
    useAppStore().info = makeAppInfo({ practical_runner_enabled: true, available: true })
    runExamCodeMock.mockResolvedValueOnce({
      preset: 'c-gcc',
      status: 'compile_error',
      duration_ms: 88,
      compile_stderr: "main.c:3:1: error: expected ';'",
      cases: [],
    })

    const { getByText } = render(QuestionInputs, {
      props: {
        q: makeQuestion('c-gcc'),
        answer: { text: 'int main() { return 0 }' },
        n: 1,
        courseId: 'AR',
        attemptId: 'att-2',
      },
      global: { plugins: [i18n], stubs },
    })

    await fireEvent.click(getByText('Run sample tests'))

    await waitFor(() => expect(getByText("main.c:3:1: error: expected ';'")).toBeTruthy())
    expect(getByText('88 ms')).toBeTruthy()
  })

  it('shows actionable unavailable alert on 503 SANDBOX_UNAVAILABLE', async () => {
    useAppStore().info = makeAppInfo({ practical_runner_enabled: true, available: true })
    runExamCodeMock.mockRejectedValueOnce(
      new ApiError(503, 'daemon stopped', undefined, { code: 'SANDBOX_UNAVAILABLE' }),
    )

    const { getByText } = render(QuestionInputs, {
      props: {
        q: makeQuestion('python'),
        answer: { text: 'print(1)' },
        n: 1,
        courseId: 'AR',
        attemptId: 'att-3',
      },
      global: { plugins: [i18n], stubs },
    })

    await fireEvent.click(getByText('Run sample tests'))

    await waitFor(() => expect(getByText('Sandbox unavailable — graded by rubric')).toBeTruthy())
  })
})

describe('ItemReview execution summary', () => {
  beforeEach(() => {
    setActivePinia(createPinia())
    useAppStore().info = makeAppInfo({ practical_runner_enabled: true, available: true })
  })

  function makeAttemptItem(exec: ExecResult): AttemptItem {
    return {
      n: 1,
      concept: 'c1',
      concept_title: 'Pointers',
      topic: 't1',
      variant: 'v1',
      points: 5,
      sources: [],
      q: makeQuestion('c-gcc'),
      answer: { text: 'int main() { return 0; }', confidence: 'sure' },
      auto: null,
      exec,
      grading: { status: 'graded', pts: 4, max: 5 },
    }
  }

  it('renders preset, pass count, duration, and expandable case details', async () => {
    const item = makeAttemptItem({
      preset: 'c-gcc',
      status: 'ok',
      duration_ms: 215,
      cases: [
        { name: 'case_basic', passed: true, weight: 2 },
        { name: 'case_edge', passed: false, expected: '0', actual: '1', stderr: 'Assertion failed', weight: 1 },
      ],
    })

    const { getByText } = render(ItemReview, {
      props: { it: item, course: 'AR', contestable: true },
      global: { plugins: [i18n], stubs },
    })

    expect(getByText('Execution summary')).toBeTruthy()
    expect(getByText('c-gcc')).toBeTruthy()
    expect(getByText('1/2 passed')).toBeTruthy()
    expect(getByText('215 ms')).toBeTruthy()

    await fireEvent.click(getByText('Execution summary'))
    expect(getByText('case_basic')).toBeTruthy()
    expect(getByText('case_edge')).toBeTruthy()
    expect(getByText('Assertion failed')).toBeTruthy()
  })

  it('renders unavailable notice with compile_stderr and settings link when exec.status is unavailable', () => {
    const item = makeAttemptItem({
      preset: 'rust',
      status: 'unavailable',
      duration_ms: 0,
      compile_stderr: 'daemon not running',
      cases: [],
    })

    const { getByText } = render(ItemReview, {
      props: { it: item, course: 'AR', contestable: true },
      global: { plugins: [i18n], stubs },
    })

    expect(getByText('Sandbox unavailable — graded by rubric')).toBeTruthy()
    expect(getByText('rust')).toBeTruthy()
    expect(getByText('daemon not running')).toBeTruthy()
    expect(getByText('Set up in Settings').getAttribute('href')).toBe('/settings#sec-sandbox')
  })

  it('shows inline setup link in QuestionInputs when question has env + sample_tests and sandbox is unavailable', () => {
    useAppStore().info = makeAppInfo({ practical_runner_enabled: false, available: false })
    const q = { ...makeQuestion('python'), sample_tests: ['assert add(1, 2) == 3'] }
    const { getByText } = render(QuestionInputs, {
      props: {
        q,
        answer: { text: 'def add(a, b): return a + b' },
        n: 1,
        courseId: 'AR',
        attemptId: 'att-4',
      },
      global: { plugins: [i18n], stubs },
    })

    expect(getByText('Set up in Settings').getAttribute('href')).toBe('/settings#sec-sandbox')
  })
})
