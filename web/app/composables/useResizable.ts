// Smooth pointer-captured drag-to-resize composable with localStorage persistence,
// double-click reset, and keyboard accessibility (ArrowLeft/Right/Up/Down).
import { onBeforeUnmount, ref } from 'vue'

export interface ResizableOptions {
  storageKey: string
  defaultSize: number
  min: number
  max: number | (() => number)
  axis: 'horizontal' | 'vertical'
  /** +1 when dragging right/down grows the pane; -1 when dragging left/up grows it (right-docked panel). */
  direction: 1 | -1
}

function clampSize(val: number, min: number, max: number | (() => number)): number {
  const hi = typeof max === 'function' ? max() : max
  return Math.round(Math.max(min, Math.min(hi, val)))
}

function readStored(key: string, fallback: number): number {
  if (typeof window === 'undefined' || !window.localStorage) return fallback
  try {
    const raw = window.localStorage.getItem(key)
    const n = raw ? Number(raw) : NaN
    return Number.isFinite(n) && n > 0 ? n : fallback
  } catch {
    return fallback
  }
}

function writeStored(key: string, val: number) {
  if (typeof window === 'undefined' || !window.localStorage) return
  try {
    window.localStorage.setItem(key, String(Math.round(val)))
  } catch {
    /* ignore */
  }
}

export function useResizable(opts: ResizableOptions) {
  const size = ref<number>(clampSize(readStored(opts.storageKey, opts.defaultSize), opts.min, opts.max))
  const dragging = ref(false)
  let startPos = 0
  let startSize = 0
  let activeEl: HTMLElement | null = null
  let activePointerId: number | null = null

  function onMove(ev: PointerEvent) {
    if (!dragging.value) return
    const pos = opts.axis === 'horizontal' ? ev.clientX : ev.clientY
    const delta = (pos - startPos) * opts.direction
    size.value = clampSize(startSize + delta, opts.min, opts.max)
  }

  function finishDrag() {
    if (!dragging.value) return
    dragging.value = false
    if (activeEl && activePointerId !== null) {
      try {
        activeEl.releasePointerCapture(activePointerId)
      } catch {
        /* ignore */
      }
    }
    activeEl = null
    activePointerId = null
    window.removeEventListener('pointermove', onMove)
    window.removeEventListener('pointerup', finishDrag)
    window.removeEventListener('pointercancel', finishDrag)
    document.body.style.userSelect = ''
    document.body.style.cursor = ''
    writeStored(opts.storageKey, size.value)
  }

  function onPointerDown(ev: PointerEvent) {
    if (ev.button !== 0) return
    ev.preventDefault()
    dragging.value = true
    startPos = opts.axis === 'horizontal' ? ev.clientX : ev.clientY
    startSize = size.value
    activeEl = ev.currentTarget instanceof HTMLElement ? ev.currentTarget : null
    activePointerId = ev.pointerId
    if (activeEl) {
      try {
        activeEl.setPointerCapture(ev.pointerId)
      } catch {
        /* ignore */
      }
    }
    document.body.style.userSelect = 'none'
    document.body.style.cursor = opts.axis === 'horizontal' ? 'col-resize' : 'row-resize'
    window.addEventListener('pointermove', onMove)
    window.addEventListener('pointerup', finishDrag)
    window.addEventListener('pointercancel', finishDrag)
  }

  function onKeydown(ev: KeyboardEvent) {
    const step = ev.shiftKey ? 40 : 16
    const incKey = opts.axis === 'horizontal' ? (opts.direction === -1 ? 'ArrowLeft' : 'ArrowRight') : (opts.direction === -1 ? 'ArrowUp' : 'ArrowDown')
    const decKey = opts.axis === 'horizontal' ? (opts.direction === -1 ? 'ArrowRight' : 'ArrowLeft') : (opts.direction === -1 ? 'ArrowDown' : 'ArrowUp')
    if (ev.key === incKey) {
      ev.preventDefault()
      size.value = clampSize(size.value + step, opts.min, opts.max)
      writeStored(opts.storageKey, size.value)
    } else if (ev.key === decKey) {
      ev.preventDefault()
      size.value = clampSize(size.value - step, opts.min, opts.max)
      writeStored(opts.storageKey, size.value)
    } else if (ev.key === 'Home') {
      ev.preventDefault()
      size.value = clampSize(opts.defaultSize, opts.min, opts.max)
      writeStored(opts.storageKey, size.value)
    }
  }

  function reset() {
    size.value = clampSize(opts.defaultSize, opts.min, opts.max)
    writeStored(opts.storageKey, size.value)
  }

  onBeforeUnmount(finishDrag)

  return { size, dragging, onPointerDown, onKeydown, reset }
}
