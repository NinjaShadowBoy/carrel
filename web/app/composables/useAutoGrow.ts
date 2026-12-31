import { nextTick, onBeforeUnmount, watch, type Ref } from 'vue'

/**
 * Keep a textarea as tall as its text. CSS `field-sizing: content` does this
 * alone in Chromium; the desktop app's WebKit and Firefox need the measurement.
 * The CSS `max-height` still applies, and the field scrolls past it.
 */
export function useAutoGrow(field: Ref<HTMLTextAreaElement | null>, text: Ref<string>) {
  if (typeof CSS !== 'undefined' && CSS.supports?.('field-sizing', 'content')) return
  let width = 0
  function fit() {
    const el = field.value
    if (!el) return
    el.style.height = 'auto'
    el.style.height = `${el.scrollHeight}px`
  }
  const ro = typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(([entry]) => {
    const now = entry?.contentRect.width ?? 0
    if (now !== width) { width = now; fit() }
  })
  watch(field, (el) => { ro?.disconnect(); if (el) { ro?.observe(el); fit() } }, { flush: 'post' })
  watch(text, () => void nextTick(fit))
  onBeforeUnmount(() => ro?.disconnect())
}
