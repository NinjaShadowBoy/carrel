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
      {{ left > 0 ? fmtClock(left) : (upLabel ?? $t('exam.timeUp')) }}
    </span>
  </Teleport>
</template>

<style scoped>
.timer { font: 600 1.05rem/1 var(--mono); padding: 6px 10px; border-radius: var(--radius); background: var(--surface-2); color: var(--ink); }
.timer.low { background: var(--bad); color: #fff; }
@media print { .timer { display: none; } }
</style>
