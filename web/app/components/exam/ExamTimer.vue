<script setup lang="ts">
// Countdown in the app header (v1 startClock). Keeps running across reloads
// because it is computed from `started`. Warns before leaving the page.
import { computed, onBeforeUnmount, onMounted, ref } from 'vue'
import { fmtClock } from '../../lib/format'

const props = defineProps<{ started: string; limitMin: number; upLabel?: string }>()
const emit = defineEmits<{ expire: [] }>()
const now = ref(Date.now())
let fired = false
const end = computed(() => new Date(props.started).getTime() + props.limitMin * 60000)
const left = computed(() => end.value - now.value)
const low = computed(() => left.value < Math.min(120000, props.limitMin * 60000 * 0.1))

let t = 0
const beforeUnload = (e: BeforeUnloadEvent) => {
  e.preventDefault()
}
onMounted(() => {
  t = window.setInterval(() => {
    now.value = Date.now()
    if (left.value <= 0 && !fired) {
      fired = true
      emit('expire')
    }
  }, 500)
  window.addEventListener('beforeunload', beforeUnload)
})
onBeforeUnmount(() => {
  clearInterval(t)
  window.removeEventListener('beforeunload', beforeUnload)
})
</script>

<template>
  <Teleport to="#header-extra" defer>
    <span class="timer num" :class="{ low, up: left <= 0 }" role="timer" :aria-label="$t('exam.timeLeft')">
      <UIcon name="i-lucide-clock" class="size-3.5 shrink-0" aria-hidden="true" />
      <span>{{ left > 0 ? fmtClock(left) : (upLabel ?? $t('exam.timeUp')) }}</span>
    </span>
  </Teleport>
</template>

<style scoped>
.timer {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font: 600 .95rem/1 var(--sans);
  font-variant-numeric: tabular-nums;
  padding: 6px 11px;
  border-radius: 999px;
  border: 1px solid var(--rule);
  background: var(--surface);
  color: var(--ink);
  box-shadow: var(--shadow-xs);
  transition: background-color var(--t) var(--ease), border-color var(--t) var(--ease), color var(--t) var(--ease);
}
.timer.low {
  border-color: color-mix(in srgb, var(--bad) 55%, var(--rule));
  background: var(--bad-soft);
  color: var(--bad);
}
.timer.up {
  border-color: var(--bad);
  background: var(--bad);
  color: var(--surface);
}
@media (max-width: 480px) { .timer { padding: 5px 8px; font-size: .85rem; } }
@media print { .timer { display: none; } }
</style>
