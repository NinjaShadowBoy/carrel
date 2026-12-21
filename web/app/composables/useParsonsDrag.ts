// Smooth 2D pointer-based drag-and-drop controller for Parsons problems.
// Supports pool -> solution insertion, live sibling displacement, horizontal
// indent snapping (0..maxIndent), solution -> pool removal, and click-to-add.
import { onBeforeUnmount, ref, type Ref } from 'vue'
import type { ParsonsLine } from '../api/types'
import { prefersReducedMotion } from './useCourseMorph'
import {
  arrayMove,
  clampIndent,
  clearItemTransforms,
  cloneGhost,
  computeIndent,
  computeInsertIndex,
  computeVerticalTarget,
  maybeAutoScroll,
  setGhostTransform,
  type Rect,
} from './usePointerSort'

export const PARSONS_INDENT_PX = 20
export const PARSONS_MAX_INDENT = 6
const DRAG_THRESHOLD_PX = 6
const SHIFT_EASE = 'cubic-bezier(0.22, 1, 0.36, 1)'
const SHIFT_MS = 155
const SETTLE_MS = 135

interface ParsonsDragOptions {
  useIndent: () => boolean
  getPlaced: () => ParsonsLine[]
  setPlaced: (list: ParsonsLine[]) => void
  solutionZoneEl: Ref<HTMLElement | null>
  solutionListEl: Ref<HTMLElement | null>
  poolZoneEl: Ref<HTMLElement | null>
}

function pointInRect(x: number, y: number, r: DOMRect, pad = 16): boolean {
  return x >= r.left - pad && x <= r.right + pad && y >= r.top - pad && y <= r.bottom + pad
}

function measure(el: Element): Rect {
  const r = el.getBoundingClientRect()
  return { left: r.left, top: r.top, width: r.width, height: r.height }
}

export function useParsonsDrag(opts: ParsonsDragOptions) {
  const dragSource = ref<'solution' | 'pool' | null>(null)
  const overZone = ref<'solution' | 'pool' | null>(null)
  const insertIndex = ref<number | null>(null)
  const previewIndent = ref<number>(0)
  const insertLineTop = ref(0)

  let cleanupActive: (() => void) | null = null
  let suppressClickUntil = 0

  function addLine(line: number, atIndex?: number, indent = 0) {
    const next = [...opts.getPlaced()]
    const entry = { line, indent: opts.useIndent() ? clampIndent(indent, PARSONS_MAX_INDENT) : 0 }
    if (atIndex === undefined || atIndex < 0 || atIndex > next.length) next.push(entry)
    else next.splice(atIndex, 0, entry)
    opts.setPlaced(next)
  }

  function removeLine(pos: number) {
    opts.setPlaced(opts.getPlaced().filter((_, i) => i !== pos))
  }

  function moveLine(pos: number, d: number) {
    const placed = opts.getPlaced()
    const tgt = pos + d
    if (tgt < 0 || tgt >= placed.length) return
    opts.setPlaced(arrayMove(placed, pos, tgt))
  }

  function indentLine(pos: number, d: number) {
    if (!opts.useIndent()) return
    const next = opts.getPlaced().map((e) => ({ ...e }))
    const v = next[pos]!.indent + d
    if (v < 0 || v > PARSONS_MAX_INDENT) return
    next[pos]!.indent = v
    opts.setPlaced(next)
  }

  function shouldSuppressClick(): boolean {
    return Date.now() < suppressClickUntil
  }

  function resetDragState() {
    dragSource.value = null
    overZone.value = null
    insertIndex.value = null
    previewIndent.value = 0
  }

  function beginDrag(
    ev: PointerEvent,
    source: 'solution' | 'pool',
    payload: { pos?: number; line: number; baseIndent: number },
    fromHandle: boolean,
  ) {
    if (ev.button !== 0 && ev.pointerType === 'mouse') return
    if (ev.pointerType === 'touch' && !fromHandle) return
    const target = ev.target as HTMLElement | null
    if (!fromHandle && source === 'solution' && target?.closest?.('button, a, input, [data-no-drag]')) return

    const sourceEl = (ev.currentTarget as HTMLElement).closest?.('[data-parsons-item]') as HTMLElement | null
    if (!sourceEl) return

    cleanupActive?.()

    const startX = ev.clientX
    const startY = ev.clientY
    const pointerId = ev.pointerId
    const reduced = prefersReducedMotion()
    const useIndent = opts.useIndent()

    let active = false
    let ghost: HTMLElement | null = null
    let originRect: Rect = measure(sourceEl)
    let solutionItems: HTMLElement[] = []
    let solutionRects: Rect[] = []
    let gap = 6
    let solZoneRect: DOMRect | null = null
    let poolZoneRect: DOMRect | null = null
    let solContentLeft = 0
    let scrollOffsetAtStart = window.scrollY
    let lastX = startX
    let lastY = startY
    let rafId = 0
    let settleTimer: number | null = null

    let currentOverZone: 'solution' | 'pool' = source
    let currentSlot = payload.pos ?? opts.getPlaced().length
    let currentIndent = payload.baseIndent

    const applySolutionShift = (fromIdx: number, toIdx: number | null) => {
      const draggedH = originRect.height + gap
      for (let i = 0; i < solutionItems.length; i++) {
        const el = solutionItems[i]!
        if (source === 'solution' && i === fromIdx) continue
        let dy = 0
        if (source === 'solution' && toIdx !== null) {
          if (fromIdx < toIdx && i > fromIdx && i <= toIdx) dy = -draggedH
          else if (fromIdx > toIdx && i >= toIdx && i < fromIdx) dy = draggedH
        }
        el.style.transition = reduced ? 'none' : `transform ${SHIFT_MS}ms ${SHIFT_EASE}`
        el.style.transform = dy === 0 ? '' : `translate3d(0, ${dy}px, 0)`
      }
    }

    const updateInsertLine = (slot: number) => {
      if (!opts.solutionZoneEl.value || !solZoneRect) return
      const listRect = opts.solutionListEl.value?.getBoundingClientRect()
      const scrollDeltaY = window.scrollY - scrollOffsetAtStart
      const baseTop = listRect?.top ?? solZoneRect.top
      if (solutionRects.length === 0) {
        insertLineTop.value = 0
        return
      }
      if (slot <= 0) {
        insertLineTop.value = solutionRects[0]!.top - scrollDeltaY - baseTop - 3
      } else if (slot >= solutionRects.length) {
        const last = solutionRects[solutionRects.length - 1]!
        insertLineTop.value = last.top + last.height - scrollDeltaY - baseTop + 3
      } else {
        const prev = solutionRects[slot - 1]!
        const next = solutionRects[slot]!
        insertLineTop.value = ((prev.top + prev.height + next.top) / 2) - scrollDeltaY - baseTop
      }
    }

    const updateFrame = () => {
      rafId = 0
      if (!active || !ghost) return
      const scrollDeltaY = window.scrollY - scrollOffsetAtStart
      const dx = lastX - startX
      const dy = lastY - startY + scrollDeltaY
      const adjY = lastY + scrollDeltaY

      if (opts.solutionZoneEl.value) solZoneRect = opts.solutionZoneEl.value.getBoundingClientRect()
      if (opts.poolZoneEl.value) poolZoneRect = opts.poolZoneEl.value.getBoundingClientRect()

      const inSol = solZoneRect ? pointInRect(lastX, lastY, solZoneRect, 20) : false
      const inPool = poolZoneRect ? pointInRect(lastX, lastY, poolZoneRect, 18) : false

      if (source === 'pool') {
        currentOverZone = inSol ? 'solution' : 'pool'
        overZone.value = currentOverZone
        if (inSol) {
          const slot = computeInsertIndex(adjY, solutionRects)
          currentSlot = slot
          insertIndex.value = slot
          updateInsertLine(slot)
          if (useIndent) {
            currentIndent = clampIndent(Math.floor(Math.max(0, lastX - solContentLeft - 12) / PARSONS_INDENT_PX), PARSONS_MAX_INDENT)
            previewIndent.value = currentIndent
          }
          setGhostTransform(ghost, dx, dy, 1.02, 0.98)
        } else {
          insertIndex.value = null
          setGhostTransform(ghost, dx, dy, 1.02, 0.94)
        }
      } else {
        const removeIt = inPool && !inSol
        currentOverZone = removeIt ? 'pool' : 'solution'
        overZone.value = currentOverZone
        if (removeIt) {
          applySolutionShift(payload.pos!, null)
          insertIndex.value = null
          setGhostTransform(ghost, dx, dy, 0.96, 0.65)
        } else {
          const to = computeVerticalTarget(adjY, solutionRects, payload.pos!)
          currentSlot = to
          insertIndex.value = null
          applySolutionShift(payload.pos!, to)
          let ghostDx = dx
          if (useIndent) {
            currentIndent = computeIndent(startX, lastX, payload.baseIndent, PARSONS_INDENT_PX, PARSONS_MAX_INDENT)
            previewIndent.value = currentIndent
            const snappedDx = (currentIndent - payload.baseIndent) * PARSONS_INDENT_PX
            ghostDx = snappedDx + (dx - snappedDx) * 0.25
          }
          setGhostTransform(ghost, ghostDx, dy, 1.02, 0.98)
        }
      }

      maybeAutoScroll(lastY)
    }

    const activate = () => {
      active = true
      originRect = measure(sourceEl)
      solutionItems = opts.solutionListEl.value
        ? Array.from(opts.solutionListEl.value.querySelectorAll<HTMLElement>(':scope > [data-parsons-item]'))
        : []
      solutionRects = solutionItems.map(measure)
      if (solutionRects.length >= 2) {
        const measuredGap = solutionRects[1]!.top - (solutionRects[0]!.top + solutionRects[0]!.height)
        if (measuredGap >= 0 && measuredGap < 48) gap = measuredGap
      }
      solZoneRect = opts.solutionZoneEl.value?.getBoundingClientRect() ?? null
      poolZoneRect = opts.poolZoneEl.value?.getBoundingClientRect() ?? null
      solContentLeft = (solZoneRect?.left ?? originRect.left) + 8
      scrollOffsetAtStart = window.scrollY

      ghost = cloneGhost(sourceEl, originRect)
      sourceEl.classList.add('is-drag-source')
      document.documentElement.classList.add('crl-sorting')
      dragSource.value = source
      overZone.value = source
      previewIndent.value = payload.baseIndent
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
        resetDragState()
        document.documentElement.classList.remove('crl-sorting')
        cleanupActive = null
        return
      }

      suppressClickUntil = Date.now() + 250
      const ghostEl = ghost
      ghost = null
      const scrollDeltaY = window.scrollY - scrollOffsetAtStart

      const commit = () => {
        ghostEl.remove()
        sourceEl.classList.remove('is-drag-source')
        clearItemTransforms(solutionItems)
        document.documentElement.classList.remove('crl-sorting')
        resetDragState()

        if (!cancelled) {
          if (source === 'pool' && currentOverZone === 'solution') {
            addLine(payload.line, currentSlot, currentIndent)
          } else if (source === 'solution' && currentOverZone === 'pool') {
            removeLine(payload.pos!)
          } else if (source === 'solution' && currentOverZone === 'solution') {
            const from = payload.pos!
            const to = currentSlot
            if (from !== to || (useIndent && currentIndent !== payload.baseIndent)) {
              const next = arrayMove(opts.getPlaced(), from, to).map((e) => ({ ...e }))
              if (useIndent) next[to]!.indent = currentIndent
              opts.setPlaced(next)
            }
          }
        }
        cleanupActive = null
      }

      if (reduced) {
        commit()
        return
      }

      let settleDx = 0
      let settleDy = -scrollDeltaY
      let settleOpacity = 1
      let settleScale = 1

      if (!cancelled && source === 'solution' && currentOverZone === 'solution') {
        const dst = solutionRects[currentSlot]!
        settleDx = dst.left - originRect.left + (useIndent ? (currentIndent - payload.baseIndent) * PARSONS_INDENT_PX : 0)
        settleDy = dst.top - originRect.top - scrollDeltaY
      } else if (!cancelled && source === 'pool' && currentOverZone === 'solution' && solZoneRect) {
        const targetLeft = solContentLeft + (useIndent ? currentIndent * PARSONS_INDENT_PX : 0)
        const listTop = opts.solutionListEl.value?.getBoundingClientRect().top ?? solZoneRect.top
        const targetTop = solutionRects.length === 0 ? solZoneRect.top + 8 : listTop + insertLineTop.value
        settleDx = targetLeft - originRect.left
        settleDy = targetTop - originRect.top
        settleScale = 0.99
        settleOpacity = 0.85
      } else if (!cancelled && source === 'solution' && currentOverZone === 'pool') {
        settleOpacity = 0
        settleScale = 0.94
        settleDx = lastX - startX
        settleDy = lastY - startY
      }

      ghostEl.style.transition = `transform ${SETTLE_MS}ms ${SHIFT_EASE}, opacity ${SETTLE_MS}ms ${SHIFT_EASE}`
      ghostEl.style.transform = `translate3d(${settleDx}px, ${settleDy}px, 0) scale(${settleScale})`
      ghostEl.style.opacity = String(settleOpacity)
      settleTimer = window.setTimeout(commit, SETTLE_MS)
    }

    const onMove = (moveEv: PointerEvent) => {
      if (moveEv.pointerId !== pointerId) return
      lastX = moveEv.clientX
      lastY = moveEv.clientY
      if (!active) {
        if (Math.hypot(lastX - startX, lastY - startY) < DRAG_THRESHOLD_PX) return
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

    if (fromHandle) ev.preventDefault()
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
      sourceEl.classList.remove('is-drag-source')
      clearItemTransforms(solutionItems)
      document.documentElement.classList.remove('crl-sorting')
      resetDragState()
    }
  }

  onBeforeUnmount(() => {
    cleanupActive?.()
    cleanupActive = null
  })

  return {
    dragSource,
    overZone,
    insertIndex,
    previewIndent,
    insertLineTop,
    addLine,
    removeLine,
    moveLine,
    indentLine,
    shouldSuppressClick,
    beginDrag,
  }
}
