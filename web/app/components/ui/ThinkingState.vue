<script setup lang="ts">
// "The tutor is thinking": a shimmering status line that opens onto the
// steps the agent is taking (its tool calls), the current one spinning.
// Visual port of Beautiful UI's ThinkingState (MIT, beautifului.dev).
import { computed, onMounted, ref } from 'vue'
import type { Job } from '../../api/types'
import { isActive, loadLog, logs } from '../../stores/jobs'

const props = defineProps<{ job?: Job; label: string }>()
const open = ref(false)

onMounted(() => {
  if (props.job && !logs[props.job.id]) void loadLog(props.job.id)
})
const steps = computed(() => (props.job ? (logs[props.job.id] ?? []).filter((e) => e.kind === 'tool').slice(-8) : []))
const working = computed(() => !!props.job && isActive(props.job))
</script>

<template>
  <div class="flex w-full flex-col" role="status">
    <button
      type="button"
      class="-mx-1.5 flex w-fit cursor-pointer items-center gap-2 rounded-[8px] px-1.5 py-1 outline-none transition-colors duration-200 hover:bg-muted focus-visible:bg-muted"
      :aria-expanded="open"
      :disabled="!steps.length"
      @click="open = !open"
    >
      <span class="flex shrink-0 transition-colors duration-200" :class="working ? 'text-toned' : 'text-dimmed'">
        <svg width="14" height="14" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
          <path d="M12 2l2.4 7.2L22 12l-7.6 2.8L12 22l-2.4-7.2L2 12l7.6-2.8z" />
        </svg>
      </span>
      <span class="shimmer text-[13px] font-medium whitespace-nowrap">{{ label }}</span>
      <svg
        v-if="steps.length"
        width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"
        class="text-dimmed transition-transform duration-300" :class="open && 'rotate-180'" aria-hidden="true"
      ><path d="M6 9l6 6 6-6" /></svg>
    </button>

    <div
      class="grid transition-[grid-template-rows,opacity] duration-300 ease-[cubic-bezier(0.23,1,0.32,1)]"
      :class="open ? 'grid-rows-[1fr] opacity-100' : 'grid-rows-[0fr] opacity-0'"
    >
      <div class="overflow-hidden">
        <ol class="relative mt-1 ml-[5px] flex list-none flex-col gap-1 border-s border-default py-1 ps-3">
          <li v-for="(s, i) in steps" :key="i + s.t" class="flex h-6 items-center gap-2">
            <span
              v-if="working && i === steps.length - 1"
              class="spin size-3 text-toned [--spin-w:1.5px]"
              aria-hidden="true"
            ></span>
            <svg v-else width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round" class="shrink-0 text-dimmed" aria-hidden="true"><path d="M20 6L9 17l-5-5" /></svg>
            <span class="min-w-0 truncate text-[12.5px] text-toned">{{ s.text }}</span>
          </li>
        </ol>
      </div>
    </div>
  </div>
</template>

<style scoped>
/* Loading pulse across the label (state, not decoration). */
.shimmer {
  color: var(--ui-text-highlighted);
  animation: label-pulse 1.6s ease-in-out infinite;
}
@keyframes label-pulse {
  0%, 100% { opacity: 1; }
  50% { opacity: 0.58; }
}
@media (prefers-reduced-motion: reduce) {
  .shimmer { animation: none; opacity: 1; color: var(--ui-text-muted); }
}
</style>
