<script setup lang="ts">
// Fullscreen image lightbox with true two-finger pinch-to-zoom, 1-finger pan,
// double-tap / double-click zoom, Ctrl+wheel / wheel zoom, and toolbar controls.
// Sets `touch-action: none` on the stage so mobile browsers zoom only the image,
// never the underlying page.
import { computed, onBeforeUnmount, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { sanitizeDiagramSvg } from '../../lib/diagramSvg'

const props = defineProps<{
  src: string
  alt: string
  svgHtml?: string
  adaptive?: boolean
}>()
const open = defineModel<boolean>('open', { default: false })
const { t } = useI18n()

const MIN_SCALE = 1
const MAX_SCALE = 6

const stageEl = ref<HTMLElement | null>(null)
const imgEl = ref<HTMLElement | null>(null)
const scale = ref(1)
const tx = ref(0)
const ty = ref(0)
const interacting = ref(false)

const pointers = new Map<number, { x: number; y: number }>()
let lastTapTime = 0
let lastTapX = 0
let lastTapY = 0
let tapMoved = false

const pct = computed(() => `${Math.round(scale.value * 100)}%`)

// Parse the root <svg> viewBox (or width/height) so .lb-svg gets an explicit
// box inside the flex stage and never collapses to 0x0 on viewBox-only SVGs
// (such as D2 diagrams).
const svgBox = computed(() => {
  const html = props.svgHtml
  if (!html) return null
  const openTag = html.match(/<svg\b[^>]*>/i)?.[0] ?? ''
  const vb = openTag.match(/\bviewBox\s*=\s*["']([^"']+)["']/i)?.[1]
  if (vb) {
    const parts = vb.trim().split(/[\s,]+/).map(Number)
    if (parts.length === 4 && parts[2] > 0 && parts[3] > 0) {
      return { w: parts[2], h: parts[3], ratio: parts[2] / parts[3] }
    }
  }
  const w = parseFloat(openTag.match(/\bwidth\s*=\s*["']([0-9.]+)/i)?.[1] ?? '0')
  const h = parseFloat(openTag.match(/\bheight\s*=\s*["']([0-9.]+)/i)?.[1] ?? '0')
  if (w > 0 && h > 0) return { w, h, ratio: w / h }
  return { w: 960, h: 640, ratio: 1.5 }
})

// Prefix internal SVG IDs so the modal copy never collides with the inline
// <figure> SVG's <defs>, filters, or markers already mounted on the page.
const scopedSvgHtml = computed(() => {
  const html = props.svgHtml
  if (!html) return ''
  const scoped = html
    .replace(/\bid="([^"]+)"/g, 'id="lb-$1"')
    .replace(/url\(#([^)]+)\)/g, 'url(#lb-$1)')
    .replace(/\b(xlink:)?href="#([^"]+)"/g, '$1href="#lb-$2"')
  return sanitizeDiagramSvg(scoped)
})

const imgStyle = computed(() => ({
  transform: `translate3d(${tx.value}px, ${ty.value}px, 0) scale(${scale.value})`,
  transition: interacting.value ? 'none' : 'transform 180ms cubic-bezier(.22, 1, .36, 1)',
}))

const svgWrapStyle = computed(() => {
  const box = svgBox.value
  const ratio = box ? box.ratio : 1.5
  return {
    ...imgStyle.value,
    width: `min(92vw, calc(84vh * ${ratio.toFixed(4)}))`,
    height: `min(84vh, calc(92vw / ${ratio.toFixed(4)}))`,
  }
})

function reset() {
  scale.value = 1
  tx.value = 0
  ty.value = 0
}

function clamp(v: number, lo: number, hi: number) {
  return Math.min(hi, Math.max(lo, v))
}

function clampPan(nextScale = scale.value) {
  if (nextScale <= 1.001) {
    tx.value = 0
    ty.value = 0
    return
  }
  const stage = stageEl.value
  const img = imgEl.value
  if (!stage || !img) return
  const sw = stage.clientWidth
  const sh = stage.clientHeight
  const baseW = img.offsetWidth || sw
  const baseH = img.offsetHeight || sh
  const maxX = Math.max(0, (baseW * nextScale - sw) / 2 + 48)
  const maxY = Math.max(0, (baseH * nextScale - sh) / 2 + 48)
  tx.value = clamp(tx.value, -maxX, maxX)
  ty.value = clamp(ty.value, -maxY, maxY)
}

function zoomAt(targetScale: number, clientX?: number, clientY?: number) {
  const next = clamp(targetScale, MIN_SCALE, MAX_SCALE)
  const stage = stageEl.value
  if (stage && clientX !== undefined && clientY !== undefined) {
    const r = stage.getBoundingClientRect()
    const fx = clientX - (r.left + r.width / 2)
    const fy = clientY - (r.top + r.height / 2)
    const k = next / scale.value
    tx.value = fx - (fx - tx.value) * k
    ty.value = fy - (fy - ty.value) * k
  }
  scale.value = next
  clampPan(next)
}

function stepZoom(factor: number) {
  interacting.value = false
  zoomAt(scale.value * factor)
}

function onPointerDown(ev: PointerEvent) {
  if (ev.button !== 0 && ev.pointerType === 'mouse') return
  const stage = stageEl.value
  if (!stage) return
  stage.setPointerCapture(ev.pointerId)
  pointers.set(ev.pointerId, { x: ev.clientX, y: ev.clientY })
  interacting.value = true
  if (pointers.size === 1) tapMoved = false
}

function onPointerMove(ev: PointerEvent) {
  const prev = pointers.get(ev.pointerId)
  if (!prev) return
  const curr = { x: ev.clientX, y: ev.clientY }

  if (pointers.size === 1) {
    const dx = curr.x - prev.x
    const dy = curr.y - prev.y
    if (Math.hypot(dx, dy) > 4) tapMoved = true
    pointers.set(ev.pointerId, curr)
    if (scale.value > 1.001) {
      tx.value += dx
      ty.value += dy
      clampPan()
    }
    return
  }

  if (pointers.size === 2) {
    tapMoved = true
    const entries = [...pointers.entries()]
    const other = entries.find(([id]) => id !== ev.pointerId)?.[1]
    if (!other) return

    const m0x = (prev.x + other.x) / 2
    const m0y = (prev.y + other.y) / 2
    const d0 = Math.hypot(prev.x - other.x, prev.y - other.y)

    pointers.set(ev.pointerId, curr)

    const m1x = (curr.x + other.x) / 2
    const m1y = (curr.y + other.y) / 2
    const d1 = Math.hypot(curr.x - other.x, curr.y - other.y)

    if (d0 > 0 && stageEl.value) {
      const r = stageEl.value.getBoundingClientRect()
      const cx = r.left + r.width / 2
      const cy = r.top + r.height / 2
      const next = clamp(scale.value * (d1 / d0), MIN_SCALE, MAX_SCALE)
      const k = next / scale.value
      const fx = m0x - cx
      const fy = m0y - cy
      tx.value = (m1x - m0x) + fx - (fx - tx.value) * k
      ty.value = (m1y - m0y) + fy - (fy - ty.value) * k
      scale.value = next
      clampPan(next)
    }
  }
}

function onPointerUp(ev: PointerEvent) {
  if (!pointers.has(ev.pointerId)) return
  const wasSingle = pointers.size === 1
  pointers.delete(ev.pointerId)
  if (stageEl.value?.hasPointerCapture(ev.pointerId)) {
    stageEl.value.releasePointerCapture(ev.pointerId)
  }
  if (pointers.size === 0) {
    interacting.value = false
    if (scale.value < 1.02) reset()
  }

  // Double-tap / double-click toggles 1x <-> 2.5x centered on the tap point.
  if (wasSingle && !tapMoved && ev.pointerType !== 'mouse') {
    const now = Date.now()
    if (now - lastTapTime < 300 && Math.hypot(ev.clientX - lastTapX, ev.clientY - lastTapY) < 36) {
      lastTapTime = 0
      interacting.value = false
      if (scale.value > 1.1) reset()
      else zoomAt(2.5, ev.clientX, ev.clientY)
    } else {
      lastTapTime = now
      lastTapX = ev.clientX
      lastTapY = ev.clientY
    }
  }
}

function onDblClick(ev: MouseEvent) {
  interacting.value = false
  if (scale.value > 1.1) reset()
  else zoomAt(2.5, ev.clientX, ev.clientY)
}

function onWheel(ev: WheelEvent) {
  interacting.value = true
  // Trackpad pinch emits ctrlKey=true with finer deltaY; mouse wheel uses larger steps.
  const intensity = ev.ctrlKey ? 0.01 : 0.0022
  const factor = Math.exp(-ev.deltaY * intensity)
  zoomAt(scale.value * factor, ev.clientX, ev.clientY)
  interacting.value = false
}

function onKeydown(ev: KeyboardEvent) {
  if (!open.value) return
  if (ev.key === '+' || ev.key === '=') {
    ev.preventDefault()
    stepZoom(1.3)
  } else if (ev.key === '-') {
    ev.preventDefault()
    stepZoom(1 / 1.3)
  } else if (ev.key === '0') {
    ev.preventDefault()
    interacting.value = false
    reset()
  }
}

watch([open, () => props.src], ([isOpen]) => {
  pointers.clear()
  interacting.value = false
  reset()
  if (isOpen) window.addEventListener('keydown', onKeydown)
  else window.removeEventListener('keydown', onKeydown)
})

onBeforeUnmount(() => {
  window.removeEventListener('keydown', onKeydown)
})
</script>

<template>
  <UModal v-model:open="open" fullscreen :title="alt" :ui="{ body: 'lb-body', header: 'lb-head' }">
    <template #body>
      <div
        ref="stageEl"
        class="lb-stage"
        :class="{ zoomed: scale > 1.01, dragging: interacting && scale > 1.01, adaptive }"
        @pointerdown="onPointerDown"
        @pointermove="onPointerMove"
        @pointerup="onPointerUp"
        @pointercancel="onPointerUp"
        @dblclick="onDblClick"
        @wheel.prevent="onWheel"
      >
        <div
          v-if="svgHtml"
          ref="imgEl"
          class="lb-svg"
          :style="svgWrapStyle"
          v-html="scopedSvgHtml"
        />
        <img
          v-else
          ref="imgEl"
          class="lb-img"
          :src="src"
          :alt="alt"
          :style="imgStyle"
          draggable="false"
        />
        <div class="lb-controls" @pointerdown.stop @dblclick.stop>
          <UButton
            size="xs"
            variant="ghost"
            icon="i-lucide-zoom-out"
            square
            :disabled="scale <= MIN_SCALE + 0.01"
            :aria-label="t('lesson.zoomOut')"
            @click="stepZoom(1 / 1.35)"
          />
          <button
            type="button"
            class="lb-pct"
            :title="t('lesson.zoomReset')"
            :aria-label="t('lesson.zoomReset')"
            @click="interacting = false; reset()"
          >
            {{ pct }}
          </button>
          <UButton
            size="xs"
            variant="ghost"
            icon="i-lucide-zoom-in"
            square
            :disabled="scale >= MAX_SCALE - 0.01"
            :aria-label="t('lesson.zoomIn')"
            @click="stepZoom(1.35)"
          />
        </div>
      </div>
    </template>
  </UModal>
</template>

<style>
.lb-head { flex-shrink: 0; }
.lb-body {
  background: var(--figure-bg);
  padding: 0 !important;
  overflow: hidden !important;
  display: flex;
  flex: 1 1 auto;
  min-height: 0;
}
.lb-stage {
  position: relative;
  width: 100%;
  height: 100%;
  min-height: 0;
  overflow: hidden;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 20px;
  touch-action: none;
  user-select: none;
  -webkit-user-select: none;
  cursor: zoom-in;
}
.lb-stage.zoomed { cursor: grab; }
.lb-stage.dragging { cursor: grabbing; }
.lb-stage.adaptive { background: var(--surface); }
.lb-img {
  max-width: 100%;
  max-height: 100%;
  width: auto;
  height: auto;
  object-fit: contain;
  transform-origin: center center;
  will-change: transform;
  pointer-events: none;
}
.lb-svg {
  max-width: 100%;
  max-height: 100%;
  display: flex;
  align-items: center;
  justify-content: center;
  flex-shrink: 0;
  transform-origin: center center;
  will-change: transform;
  pointer-events: none;
}
.lb-svg > svg {
  width: 100% !important;
  height: 100% !important;
  display: block;
}
.lb-controls {
  position: absolute;
  bottom: max(14px, env(safe-area-inset-bottom));
  left: 50%;
  transform: translateX(-50%);
  display: inline-flex;
  align-items: center;
  gap: 2px;
  padding: 4px 6px;
  border-radius: 999px;
  background: color-mix(in srgb, var(--surface) 90%, transparent);
  backdrop-filter: blur(8px);
  border: 1px solid var(--rule);
  box-shadow: var(--shadow-m);
  z-index: 2;
}
.lb-pct {
  min-width: 48px;
  padding: 2px 6px;
  border: 0;
  background: transparent;
  color: var(--ink);
  font: 500 var(--fs-xs) var(--mono);
  font-variant-numeric: tabular-nums;
  cursor: pointer;
  border-radius: 6px;
}
.lb-pct:hover { background: var(--surface-2); }
@media (prefers-reduced-motion: reduce) {
  .lb-img { transition: none !important; }
}
</style>
