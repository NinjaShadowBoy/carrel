import { beforeEach, describe, expect, it, vi } from 'vitest'
import { createPinia, setActivePinia } from 'pinia'
import { fireEvent, render, waitFor } from '@testing-library/vue'
import { defineComponent, h, ref } from 'vue'
import CodeEditor from '~/components/exam/CodeEditor.vue'
import { isAnswered } from '~/components/exam/common'
import { resolveCodeLang } from '~/lib/codeLangs'
import { i18n } from '~/i18n'
import type { AttemptItem } from '~/api/types'

const confirmMock = vi.fn<() => Promise<boolean>>()
vi.mock('~/stores/confirm', () => ({
  confirmDialog: (...args: unknown[]) => confirmMock(...(args as [])),
}))

function makeCodeWriteItem(starterCode?: string): AttemptItem {
  return {
    n: 1,
    concept: 'c1',
    concept_title: 'Concept 1',
    topic: 't1',
    variant: 'v1',
    points: 4,
    sources: [],
    q: {
      id: 'q1',
      format: 'code_write',
      prompt: 'Implement foo',
      language: 'python',
      filename: 'foo.py',
      starter_code: starterCode,
      has_text: true,
    },
    answer: null,
    auto: null,
    grading: null,
  }
}

describe('isAnswered for code_write', () => {
  it('returns false for empty, whitespace, or unmodified starter_code', () => {
    const it = makeCodeWriteItem('def foo():\n    pass\n')
    expect(isAnswered(it, undefined)).toBe(false)
    expect(isAnswered(it, { text: '', confidence: 'sure' })).toBe(false)
    expect(isAnswered(it, { text: '   \n\t  ', confidence: 'sure' })).toBe(false)
    expect(isAnswered(it, { text: 'def foo():\n    pass', confidence: 'sure' })).toBe(false)
    expect(isAnswered(it, { text: '\n  def foo():\n    pass  \n', confidence: 'sure' })).toBe(false)
  })

  it('returns true only when edited code is non-empty and confidence is set', () => {
    const it = makeCodeWriteItem('def foo():\n    pass')
    expect(isAnswered(it, { text: 'def foo():\n    return 42' })).toBe(false)
    expect(isAnswered(it, { text: 'def foo():\n    return 42', confidence: 'unsure' })).toBe(true)
  })
})

describe('codeLangs alias mapping & indent config', () => {
  it('maps expected aliases and indent sizes', () => {
    expect(resolveCodeLang('py')?.id).toBe('python')
    expect(resolveCodeLang('PYTHON')?.indentUnit).toBe('    ')
    expect(resolveCodeLang('c')?.id).toBe('cpp')
    expect(resolveCodeLang('cpp')?.id).toBe('cpp')
    expect(resolveCodeLang('c++')?.id).toBe('cpp')
    expect(resolveCodeLang('h')?.indentUnit).toBe('    ')
    expect(resolveCodeLang('rs')?.id).toBe('rust')
    expect(resolveCodeLang('rust')?.indentUnit).toBe('    ')
    expect(resolveCodeLang('java')?.indentUnit).toBe('    ')
    expect(resolveCodeLang('sql')?.indentUnit).toBe('    ')
    expect(resolveCodeLang('js')?.id).toBe('javascript')
    expect(resolveCodeLang('javascript')?.indentUnit).toBe('  ')
    expect(resolveCodeLang('ts')?.id).toBe('typescript')
    expect(resolveCodeLang('typescript')?.indentUnit).toBe('  ')
    expect(resolveCodeLang('ex')?.id).toBe('elixir')
    expect(resolveCodeLang('exs')?.id).toBe('elixir')
    expect(resolveCodeLang('elixir')?.indentUnit).toBe('  ')
    expect(resolveCodeLang('sh')?.id).toBe('shell')
    expect(resolveCodeLang('bash')?.id).toBe('shell')
    expect(resolveCodeLang('zsh')?.id).toBe('shell')
    expect(resolveCodeLang('make')?.id).toBe('makefile')
    expect(resolveCodeLang('Makefile')?.indentUnit).toBe('\t')
    expect(resolveCodeLang('yml')?.id).toBe('yaml')
    expect(resolveCodeLang('yaml')?.indentUnit).toBe('  ')
    expect(resolveCodeLang('go')?.id).toBe('go')
    expect(resolveCodeLang('golang')?.id).toBe('go')
    expect(resolveCodeLang('rb')?.id).toBe('ruby')
    expect(resolveCodeLang('ruby')?.id).toBe('ruby')
    expect(resolveCodeLang('cs')?.id).toBe('csharp')
    expect(resolveCodeLang('c#')?.id).toBe('csharp')
    expect(resolveCodeLang('csharp')?.id).toBe('csharp')
    expect(resolveCodeLang('php')?.id).toBe('php')
    expect(resolveCodeLang('unknown-lang')).toBeNull()
    expect(resolveCodeLang('')).toBeNull()
  })

  it('loads custom simpleMode and legacy-mode language supports', async () => {
    const [ex, mk, go, rb, cs, php] = await Promise.all([
      resolveCodeLang('elixir')!.load(),
      resolveCodeLang('makefile')!.load(),
      resolveCodeLang('go')!.load(),
      resolveCodeLang('ruby')!.load(),
      resolveCodeLang('csharp')!.load(),
      resolveCodeLang('php')!.load(),
    ])
    for (const sup of [ex, mk, go, rb, cs, php]) {
      expect(sup.language).toBeTruthy()
    }
  })
})

describe('CodeEditor plain-text toggle and reset starter', () => {
  beforeEach(() => {
    setActivePinia(createPinia())
    confirmMock.mockReset()
  })

  const stubs = {
    UButton: defineComponent({
      props: ['disabled', 'type'],
      emits: ['click'],
      template: '<button :type="type || \'button\'" :disabled="disabled" @click="$emit(\'click\', $event)"><slot /></button>',
    }),
    UTextarea: defineComponent({
      props: ['id', 'modelValue', 'readonly', 'placeholder'],
      emits: ['update:modelValue'],
      template: '<textarea :id="id" :value="modelValue" :readonly="readonly" :placeholder="placeholder" @input="$emit(\'update:modelValue\', $event.target.value)" />',
    }),
  }

  it('toggles plain-text fallback and handles reset-starter confirmation', async () => {
    const starter = 'def solve():\n    pass'
    const code = ref(starter)
    const Wrapper = defineComponent({
      setup() {
        return () =>
          h(CodeEditor, {
            id: 'ed1',
            modelValue: code.value,
            language: 'python',
            filename: 'solve.py',
            starterCode: starter,
            'onUpdate:modelValue': (v: string) => {
              code.value = v
            },
          })
      },
    })

    const { container, getByText, queryByText } = render(Wrapper, {
      global: { plugins: [i18n], stubs },
    })

    expect(container.querySelector('.ce-file')?.textContent).toBe('solve.py')
    expect(container.querySelector('.ce-lang')?.textContent).toBe('Python')
    // Reset button hidden when matching starter_code
    expect(queryByText('Reset starter')).toBeNull()

    // Switch to plain text textarea fallback
    await fireEvent.click(getByText('Plain text'))
    const textarea = container.querySelector('#ed1-plain') as HTMLTextAreaElement
    expect(textarea).toBeTruthy()
    expect(textarea.value).toBe(starter)

    // Edit code -> reset button appears
    await fireEvent.update(textarea, 'def solve():\n    return 1')
    expect(code.value).toBe('def solve():\n    return 1')
    const resetBtn = getByText('Reset starter')

    // Cancel reset -> code stays edited
    confirmMock.mockResolvedValueOnce(false)
    await fireEvent.click(resetBtn)
    await waitFor(() => expect(confirmMock).toHaveBeenCalledTimes(1))
    expect(code.value).toBe('def solve():\n    return 1')

    // Confirm reset -> code reverts to starter_code
    confirmMock.mockResolvedValueOnce(true)
    await fireEvent.click(resetBtn)
    await waitFor(() => expect(code.value).toBe(starter))
    expect(queryByText('Reset starter')).toBeNull()
  })

  it('hides action buttons in readonly mode', () => {
    const { container, queryByText } = render(CodeEditor, {
      props: {
        modelValue: 'fn main() {}',
        language: 'rust',
        filename: 'main.rs',
        starterCode: '// start',
        readonly: true,
      },
      global: { plugins: [i18n], stubs },
    })

    expect(container.querySelector('.ce-file')?.textContent).toBe('main.rs')
    expect(container.querySelector('.ce-lang')?.textContent).toBe('Rust')
    expect(queryByText('Reset starter')).toBeNull()
    expect(queryByText('Plain text')).toBeNull()
  })
})
