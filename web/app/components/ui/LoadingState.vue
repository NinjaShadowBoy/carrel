<script setup lang="ts">
// Long-running work: a 3x3 pixel grid with a chevron wavefront, a
// shimmering label and the elapsed time. Visual port of Beautiful UI's
// LoadingState (MIT, beautifului.dev), Drive / Dots / Orbit variants.
// `since` counts from a job's start, so the time survives a page reload.
import { computed, onBeforeUnmount, ref } from 'vue'

const props = withDefaults(defineProps<{ label: string; since?: string; variant?: 'drive' | 'dots' | 'orbit'; timer?: boolean }>(), {
  since: undefined,
  variant: 'drive',
  timer: true,
})

const chevron = Array.from({ length: 9 }, (_, i) => ((i % 3) + Math.abs(Math.floor(i / 3) - 1)) * 90)
const ORBIT_ORDER = [0, 1, 2, 5, 8, 7, 6, 3]
const orbit = Array.from({ length: 9 }, (_, i) => {
  const k = ORBIT_ORDER.indexOf(i)
  return k === -1 ? null : k * 110
})
const pattern = computed(() =>
  props.variant === 'orbit' ? { delays: orbit, dur: 950, round: false } : { delays: chevron, dur: 650, round: props.variant === 'dots' },
)

const start = Date.now()
const now = ref(Date.now())
const tick = setInterval(() => (now.value = Date.now()), 100)
onBeforeUnmount(() => clearInterval(tick))
const elapsed = computed(() => {
  const from = props.since ? Date.parse(props.since) : start
  const s = Math.max(0, (now.value - (Number.isNaN(from) ? start : from)) / 1000)
  return s < 60 ? `${s.toFixed(1)}s` : `${Math.floor(s / 60)}m ${(s % 60).toFixed(0).padStart(2, '0')}s`
})
</script>

<template>
  <div role="status" class="flex w-fit max-w-full items-center gap-2.5">
    <span aria-hidden="true" class="grid shrink-0 grid-cols-[repeat(3,4px)] gap-[1.5px]">
      <span
        v-for="(delay, i) in pattern.delays"
        :key="i"
        class="pixel size-[4px] bg-current text-highlighted"
        :class="pattern.round ? 'rounded-full' : 'rounded-[1px]'"
        :style="{ opacity: delay === null ? 0.07 : 0.15, animation: delay === null ? 'none' : `pixel-on ${pattern.dur}ms ease-in-out ${delay}ms infinite` }"
      />
    </span>
    <span class="shimmer min-w-0 text-[13px] font-medium">{{ label }}</span>
    <span v-if="timer" class="shrink-0 font-mono text-[12px] text-dimmed tabular-nums">{{ elapsed }}</span>
  </div>
</template>

<style scoped>
.shimmer {
  color: var(--ui-text-highlighted);
  animation: label-pulse 1.6s ease-in-out infinite;
}
@keyframes label-pulse {
  0%, 100% { opacity: 1; }
  50% { opacity: 0.58; }
}
@keyframes pixel-on {
  0%, 100% { opacity: 0.15; }
  18%, 42% { opacity: 1; }
  62% { opacity: 0.15; }
}
/* Reduced motion: the grid stays dim and the label plain; the time still ticks. */
@media (prefers-reduced-motion: reduce) {
  .shimmer { animation: none; opacity: 1; color: var(--ui-text-muted); }
  .pixel { animation: none !important; }
}
</style>
