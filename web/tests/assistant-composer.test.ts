import { cleanup, render } from '@testing-library/vue'
import { afterEach, expect, it, vi } from 'vitest'
import InlineComposer from '~/components/assistant/InlineComposer.vue'
import { defineComponent, h } from 'vue'

afterEach(cleanup)

it('keeps Up and Down inside the composer while preserving native caret movement', () => {
  const onComposerKey = vi.fn()
  const onOutsideKey = vi.fn((event: Event) => {
    const target = event.target as HTMLElement
    target.textContent = 'Previous message'
  })
  const panel = defineComponent(() => () => h('div', { onKeydown: onOutsideKey }, [
    h(InlineComposer, { placeholder: 'Message', onKeydown: onComposerKey }),
  ]))
  const { getByRole } = render(panel)
  const editor = getByRole('textbox')
  editor.textContent = 'Current draft'
  for (const key of ['ArrowUp', 'ArrowDown']) {
    const event = new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true })
    expect(editor.dispatchEvent(event)).toBe(true)
    expect(editor.textContent).toBe('Current draft')
  }
  expect(onComposerKey).toHaveBeenCalledTimes(2)
  expect(onOutsideKey).not.toHaveBeenCalled()
})

it('lets the composer menu handle arrows instead of moving the caret', () => {
  const onComposerKey = vi.fn((event: Event) => event.preventDefault())
  const { getByRole } = render(InlineComposer, {
    props: { placeholder: 'Message', onKeydown: onComposerKey },
  })
  const event = new KeyboardEvent('keydown', { key: 'ArrowUp', bubbles: true, cancelable: true })
  expect(getByRole('textbox').dispatchEvent(event)).toBe(false)
  expect(onComposerKey).toHaveBeenCalledWith(event)
})
