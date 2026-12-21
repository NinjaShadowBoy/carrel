// Smooth, GPU-only Pointer Events drag-and-drop helper for lists and 2D grids.
// Works identically across WebKitGTK (Tauri), Firefox, Chromium, Safari, and
// touchscreens without relying on HTML5 native Drag & Drop quirks.
import { onBeforeUnmount } from 'vue'
import { prefersReducedMotion } from './useCourseMorph'

export interface Rect {
  left: number
  top: number
  width: number
  height: number
}

export interface SortDropResult {
  from: number
  to: number
  indent?: number
}

export interface VerticalSortOptions {
  /** Container element holding `[data-sort-item]` direct/descendant rows. */
  getContainer: () => HTMLElement | null
  /** Optional gap fallback if CSS gap cannot be measured from sibling rects. */
  gap?: number
  /** Disable drag start (e.g. when list has <= 1 item). */
  disabled?: () => boolean
  /** Layout mode: 1D vertical stack (default) or 2D wrapped grid. */
  mode?: 'vertical' | 'grid'
  /** Called once a drag commits a reorder (with `from !== to`). */
  onDrop: (result: SortDropResult) => void
  /** Optional callback whenever the active drag state changes. */
  onActiveChange?: (fromIndex: number | null, overIndex: number | null) => void
  /** Optional horizontal indent step size in px (enables 2D dragging). */
  indentStepPx?: number
  /** Returns initial indent level for the dragged item. */
  getItemIndent?: (index: number) => number
  /** Max allowed indent level (default 6). */
  maxIndent?: number
  /** Optional callback reporting live snapped indent level while dragging. */
  onIndentPreview?: (indent: number | null) => void
  /** Selector for inner interactive elements that should NOT initiate drag. */
  ignoreSelector?: string
}

const DRAG_THRESHOLD_PX = 6
const SHIFT_EASE = 'cubic-bezier(0.22, 1, 0.36, 1)'
const SHIFT_MS = 155
const SETTLE_MS = 135
const EDGE_SCROLL_PX = 64
const EDGE_SCROLL_SPEED = 14

export function arrayMove<T>(list: readonly T[], from: number, to: number): T[] {
  if (from === to || from < 0 || to < 0 || from >= list.length || to >= list.length) {
    return [...list]
  }
  const next = [...list]
  const [item] = next.splice(from, 1)
  next.splice(to, 0, item!)
  return next
}

export function clampIndent(level: number, max = 6): number {
  if (!Number.isFinite(level)) return 0
  return Math.max(0, Math.min(max, Math.round(level)))
}

export function computeIndent(
  startX: number,
  currentX: number,
  baseIndent: number,
  stepPx = 20,
  max = 6,
): number {
  if (stepPx <= 0) return clampIndent(baseIndent, max)
  const delta = Math.round((currentX - startX) / stepPx)
  return clampIndent(baseIndent + delta, max)
}

/** Insertion slot (0..rects.length) for a vertical stack via midpoint tests. */
export function computeInsertIndex(
  pointerY: number,
  rects: readonly Pick<Rect, 'top' | 'height'>[],
): number {
  for (let i = 0; i < rects.length; i++) {
    const r = rects[i]!
    if (pointerY < r.top + r.height / 2) return i
  }
  return rects.length
}

/** Target reorder index (0..rects.length-1) when moving item `from` vertically. */
export function computeVerticalTarget(
  pointerY: number,
  rects: readonly Pick<Rect, 'top' | 'height'>[],
  from: number,
): number {
  if (rects.length <= 1) return 0
  let target = from
  for (let i = 0; i < rects.length; i++) {
    if (i === from) continue
    const r = rects[i]!
    const mid = r.top + r.height / 2
    if (i < from && pointerY < mid) {
      return i
    }
    if (i > from && pointerY > mid) {
      target = i
    }
  }
  return target
}

/** Target reorder index (0..rects.length-1) for a 2D wrapped grid. */
export function computeGridTarget(
  pointerX: number,
  pointerY: number,
  rects: readonly Rect[],
  from: number,
): number {
  if (rects.length <= 1) return 0
  for (let i = 0; i < rects.length; i++) {
    const r = rects[i]!
    if (pointerX >= r.left && pointerX <= r.left + r.width && pointerY >= r.top && pointerY <= r.top + r.height) {
      return i
    }
  }
  let best = from
  let bestDist = Number.POSITIVE_INFINITY
  for (let i = 0; i < rects.length; i++) {
    const r = rects[i]!
    const cx = r.left + r.width / 2
    const cy = r.top + r.height / 2
    const d = (pointerX - cx) ** 2 + (pointerY - cy) ** 2
    if (d < bestDist) {
      bestDist = d
      best = i
    }
  }
  return best
}

function measureRect(el: Element): Rect {
  const r = el.getBoundingClientRect()
  return { left: r.left, top: r.top, width: r.width, height: r.height }
}

export function cloneGhost(el: HTMLElement, rect: Rect): HTMLElement {
  const ghost = el.cloneNode(true) as HTMLElement
  ghost.classList.add('crl-drag-ghost')
  ghost.classList.remove('is-drag-source')
  ghost.removeAttribute('data-sort-item')
  ghost.removeAttribute('id')
  ghost.setAttribute('aria-hidden', 'true')
  ghost.style.position = 'fixed'
  ghost.style.left = `${rect.left}px`
  ghost.style.top = `${rect.top}px`
  ghost.style.width = `${rect.width}px`
  ghost.style.height = `${rect.height}px`
  ghost.style.margin = '0'
  ghost.style.boxSizing = 'border-box'
  ghost.style.pointerEvents = 'none'
  ghost.style.zIndex = '9999'
  ghost.style.transformOrigin = 'center center'
  ghost.style.willChange = 'transform'
  document.body.appendChild(ghost)
  return ghost
}

export function setGhostTransform(
  ghost: HTMLElement,
  dx: number,
  dy: number,
  scale = 1.02,
  opacity?: number,
) {
  ghost.style.transform = `translate3d(${dx}px, ${dy}px, 0) scale(${scale})`
  if (opacity !== undefined) ghost.style.opacity = String(opacity)
}

export function clearItemTransforms(items: readonly HTMLElement[]) {
  for (const el of items) {
    el.style.transition = 'none'
    el.style.transform = ''
    el.classList.remove('is-drag-source')
  }
}

export function maybeAutoScroll(clientY: number) {
  if (typeof window === 'undefined') return
  const vh = window.innerHeight
  if (clientY < EDGE_SCROLL_PX) {
    const ratio = 1 - Math.max(0, clientY) / EDGE_SCROLL_PX
    window.scrollBy({ top: -Math.ceil(ratio * EDGE_SCROLL_SPEED), behavior: 'instant' as ScrollBehavior })
  } else if (clientY > vh - EDGE_SCROLL_PX) {
    const ratio = 1 - Math.max(0, vh - clientY) / EDGE_SCROLL_PX
    window.scrollBy({ top: Math.ceil(ratio * EDGE_SCROLL_SPEED), behavior: 'instant' as ScrollBehavior })
  }
}

/**
 * Reusable pointer-driven sortable composable for 1D vertical lists and 2D grids.
 * Call `startDrag($event, index)` from `@pointerdown` on each `[data-sort-item]`.
 */
export function usePointerSort(options: VerticalSortOptions) {
  let cleanupActive: (() => void) | null = null

  function isIgnoredTarget(target: EventTarget | null, fromHandle: boolean): boolean {
    if (fromHandle) return false
    const el = target as HTMLElement | null
    if (!el || typeof el.closest !== 'function') return false
    const selector = options.ignoreSelector ?? 'button, a, input, textarea, select, [data-no-drag]'
    return Boolean(el.closest(selector))
  }

  function startDrag(ev: PointerEvent, fromIndex: number, fromHandle = false) {
    if (ev.button !== 0 && ev.pointerType === 'mouse') return
    if (options.disabled?.()) return
    // On touchscreens, only start drag from the explicit grip handle so page scrolling stays natural.
    if (ev.pointerType === 'touch' && !fromHandle) return
    if (isIgnoredTarget(ev.target, fromHandle)) return

    const container = options.getContainer()
    if (!container) return
    const items = Array.from(container.querySelectorAll<HTMLElement>(':scope > [data-sort-item]'))
    if (items.length <= 1 || !items[fromIndex]) return

    cleanupActive?.()

    const startX = ev.clientX
    const startY = ev.clientY
    const pointerId = ev.pointerId
    const reduced = prefersReducedMotion()
    const mode = options.mode ?? 'vertical'
    const baseIndent = options.getItemIndent?.(fromIndex) ?? 0
    const indentStep = options.indentStepPx ?? 0
    const maxIndent = options.maxIndent ?? 6

    let active = false
    let ghost: HTMLElement | null = null
    let rects: Rect[] = []
    let overIndex = fromIndex
    let previewIndent = baseIndent
    let lastClientX = startX
    let lastClientY = startY
    let rafId = 0
    let settleTimer: number | null = null
    let scrollOffsetAtStart = window.scrollY
    let gap = options.gap ?? 0

    const applyDisplacement = (to: number) => {
      if (mode === 'grid') {
        const mapped = arrayMove(items.map((_, i) => i), fromIndex, to)
        for (let slot = 0; slot < mapped.length; slot++) {
          const itemIdx = mapped[slot]!
          const el = items[itemIdx]!
          if (itemIdx === fromIndex) continue
          const src = rects[itemIdx]!
          const dst = rects[slot]!
          const dx = dst.left - src.left
          const dy = dst.top - src.top
          el.style.transition = reduced ? 'none' : `transform ${SHIFT_MS}ms ${SHIFT_EASE}`
          el.style.transform = dx === 0 && dy === 0 ? '' : `translate3d(${dx}px, ${dy}px, 0)`
        }
        return
      }

      const draggedHeight = rects[fromIndex]!.height + gap
      for (let i = 0; i < items.length; i++) {
        if (i === fromIndex) continue
        const el = items[i]!
        let dy = 0
        if (fromIndex < to && i > fromIndex && i <= to) dy = -draggedHeight
        else if (fromIndex > to && i >= to && i < fromIndex) dy = draggedHeight
        el.style.transition = reduced ? 'none' : `transform ${SHIFT_MS}ms ${SHIFT_EASE}`
        el.style.transform = dy === 0 ? '' : `translate3d(0, ${dy}px, 0)`
      }
    }

    const updateFrame = () => {
      rafId = 0
      if (!active || !ghost) return
      const scrollDeltaY = window.scrollY - scrollOffsetAtStart
      const dx = lastClientX - startX
      const dy = lastClientY - startY + scrollDeltaY

      let ghostDx = dx
      if (indentStep > 0) {
        const nextIndent = computeIndent(startX, lastClientX, baseIndent, indentStep, maxIndent)
        if (nextIndent !== previewIndent) {
          previewIndent = nextIndent
          options.onIndentPreview?.(previewIndent)
        }
        ghostDx = (previewIndent - baseIndent) * indentStep + (dx - (previewIndent - baseIndent) * indentStep) * 0.25
      }
      setGhostTransform(ghost, ghostDx, dy, 1.02)

      const adjY = lastClientY + scrollDeltaY
      const next = mode === 'grid'
        ? computeGridTarget(lastClientX, adjY, rects, fromIndex)
        : computeVerticalTarget(adjY, rects, fromIndex)
      if (next !== overIndex) {
        overIndex = next
        applyDisplacement(overIndex)
        options.onActiveChange?.(fromIndex, overIndex)
      }
      maybeAutoScroll(lastClientY)
    }

    const activate = () => {
      active = true
      rects = items.map(measureRect)
      if (mode === 'vertical' && rects.length >= 2 && options.gap === undefined) {
        const measuredGap = rects[1]!.top - (rects[0]!.top + rects[0]!.height)
        if (measuredGap >= 0 && measuredGap < 64) gap = measuredGap
      }
      scrollOffsetAtStart = window.scrollY
      ghost = cloneGhost(items[fromIndex]!, rects[fromIndex]!)
      items[fromIndex]!.classList.add('is-drag-source')
      document.documentElement.classList.add('crl-sorting')
      options.onActiveChange?.(fromIndex, overIndex)
      if (indentStep > 0) options.onIndentPreview?.(previewIndent)
      updateFrame()
    }

    const detach = () => {
      if (rafId) {
        cancelAnimationFrame(rafId)
        rafId = 0
      }
      window.removeEventListener('pointermove', onMove)
      window.removeEventListener('pointerup', onUp)
      window.removeEventListener('pointercancel', onCancel)
      window.removeEventListener('keydown', onKey)
    }

    const finish = (cancelled: boolean) => {
      detach()
      if (settleTimer !== null) {
        window.clearTimeout(settleTimer)
        settleTimer = null
      }
      if (!active || !ghost) {
        document.documentElement.classList.remove('crl-sorting')
        options.onActiveChange?.(null, null)
        options.onIndentPreview?.(null)
        cleanupActive = null
        return
      }

      const finalTo = cancelled ? fromIndex : overIndex
      const finalIndent = cancelled ? baseIndent : previewIndent
      const changed = !cancelled && (finalTo !== fromIndex || (indentStep > 0 && finalIndent !== baseIndent))
      const ghostEl = ghost
      ghost = null

      const finalizeDom = () => {
        ghostEl.remove()
        clearItemTransforms(items)
        document.documentElement.classList.remove('crl-sorting')
        options.onActiveChange?.(null, null)
        options.onIndentPreview?.(null)
        if (changed) {
          options.onDrop({
            from: fromIndex,
            to: finalTo,
            ...(indentStep > 0 ? { indent: finalIndent } : {}),
          })
        }
        cleanupActive = null
      }

      if (reduced) {
        finalizeDom()
        return
      }

      const src = rects[fromIndex]!
      const dst = rects[finalTo]!
      const scrollDeltaY = window.scrollY - scrollOffsetAtStart
      const settleDx = dst.left - src.left + (indentStep > 0 ? (finalIndent - baseIndent) * indentStep : 0)
      const settleDy = dst.top - src.top - scrollDeltaY
      ghostEl.style.transition = `transform ${SETTLE_MS}ms ${SHIFT_EASE}, box-shadow ${SETTLE_MS}ms ${SHIFT_EASE}`
      ghostEl.style.transform = `translate3d(${settleDx}px, ${settleDy}px, 0) scale(1)`
      settleTimer = window.setTimeout(finalizeDom, SETTLE_MS)
    }

    const onMove = (moveEv: PointerEvent) => {
      if (moveEv.pointerId !== pointerId) return
      lastClientX = moveEv.clientX
      lastClientY = moveEv.clientY
      if (!active) {
        const dist = Math.hypot(lastClientX - startX, lastClientY - startY)
        if (dist < DRAG_THRESHOLD_PX) return
        activate()
      }
      moveEv.preventDefault()
      if (!rafId) rafId = requestAnimationFrame(updateFrame)
    }

    const onUp = (upEv: PointerEvent) => {
      if (upEv.pointerId !== pointerId) return
      finish(false)
    }

    const onCancel = (cancelEv: PointerEvent) => {
      if (cancelEv.pointerId !== pointerId) return
      finish(true)
    }

    const onKey = (keyEv: KeyboardEvent) => {
      if (keyEv.key === 'Escape') {
        keyEv.preventDefault()
        finish(true)
      }
    }

    // Prevent text selection while dragging with mouse / handle.
    if (fromHandle || ev.pointerType === 'mouse') {
      ev.preventDefault()
    }

    window.addEventListener('pointermove', onMove, { passive: false })
    window.addEventListener('pointerup', onUp)
    window.addEventListener('pointercancel', onCancel)
    window.addEventListener('keydown', onKey)

    cleanupActive = () => {
      detach()
      if (settleTimer !== null) {
        window.clearTimeout(settleTimer)
        settleTimer = null
      }
      if (ghost) {
        ghost.remove()
        ghost = null
      }
      clearItemTransforms(items)
      document.documentElement.classList.remove('crl-sorting')
      options.onActiveChange?.(null, null)
      options.onIndentPreview?.(null)
    }
  }

  onBeforeUnmount(() => {
    cleanupActive?.()
    cleanupActive = null
  })

  return { startDrag }
}
