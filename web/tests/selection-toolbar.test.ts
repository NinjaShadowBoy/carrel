import { describe, expect, it, vi } from 'vitest'
import { fireEvent, render } from '@testing-library/vue'
import { defineComponent, h, ref } from 'vue'
import SelectionToolbar from '~/components/lesson/SelectionToolbar.vue'
import { i18n } from '~/i18n'

function mount(onAct: (kind: string, text: string) => void, onClose = () => {}) {
  const text = ref('')
  const rect = ref({ left: 100, top: 400, bottom: 420, width: 80 } as DOMRect)
  const Host = defineComponent({
    setup: () => () => h(SelectionToolbar, {
      modelValue: text.value,
      'onUpdate:modelValue': (v: string) => { text.value = v },
      rect: rect.value,
      onAct,
      onClose,
    }),
  })
  return { text, rect, ...render(Host, { global: { plugins: [i18n], stubs: { Icon: true } } }) }
}

describe('question about a selected passage', () => {
  it('sends the typed question, keeps it while the page scrolls, and offers shortcuts only when empty', async () => {
    const act = vi.fn()
    const view = mount(act)
    const field = view.getByRole('textbox', { name: 'Your question' }) as HTMLTextAreaElement
    expect(field.tagName).toBe('TEXTAREA')
    expect(view.queryByText('Explain')).not.toBeNull()

    await fireEvent.update(field, 'Why a majority?')
    expect(view.text.value).toBe('Why a majority?')
    expect(view.queryByText('Explain')).toBeNull()

    view.rect.value = { ...view.rect.value, top: 300, bottom: 320 } as DOMRect
    await Promise.resolve()
    expect(field.value).toBe('Why a majority?')

    await fireEvent.keyDown(field, { key: 'Enter' })
    expect(act).toHaveBeenCalledWith('ask', 'Why a majority?')
  })

  it('runs a shortcut and closes on Escape', async () => {
    const act = vi.fn()
    const close = vi.fn()
    const view = mount(act, close)
    await fireEvent.click(view.getByText('Example'))
    expect(act).toHaveBeenCalledWith('example', '')
    await fireEvent.keyDown(view.getByRole('textbox'), { key: 'Escape' })
    expect(close).toHaveBeenCalled()
  })
})
