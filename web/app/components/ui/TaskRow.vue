<script setup lang="ts">
import InlineText from '~/components/ui/InlineText.vue'
// A status row that expands to show details. Visual port of Beautiful UI's
// TaskRows (MIT, beautifului.dev): status badge, label, meta, status pill,
// chevron, and a detail panel that slides open under a guide line. The
// #badge slot optionally replaces the status badge.
// Under the label, a second line carries the meta (course dot, course, time)
// and, while the row is closed, one line of detail: what the task is doing
// now, or how it ended.
defineProps<{
  state: 'running' | 'queued' | 'done' | 'failed' | 'cancelled'
  label: string
  meta?: string
  pill?: string
  open: boolean
  /** colour of the dot inside the progress ring (e.g. the course colour) */
  dot?: string
  /** colour of the dot before the meta (e.g. the course colour) */
  metaDot?: string
  /** one line under the label while closed */
  detail?: string
  detailTone?: 'muted' | 'live' | 'error'
}>()
defineEmits<{ toggle: [] }>()

const R = 11 // ring radius for a 24px badge with a 2px stroke
const C = 2 * Math.PI * R
</script>

<template>
  <div class="overflow-hidden border-b border-default transition-colors duration-200 last:border-b-0 hover:bg-muted/60">
    <button
      type="button"
      class="flex min-h-11 w-full cursor-pointer items-center gap-2.5 px-2.5 py-2 text-left outline-none focus-visible:bg-muted focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-primary"
      :aria-expanded="open"
      @click="$emit('toggle')"
    >
      <!-- status badge -->
      <span v-if="$slots.badge" class="-ms-2 flex size-16 shrink-0 items-center justify-center sm:size-[4.5rem]">
        <slot name="badge" />
      </span>
      <span v-else class="flex size-6 shrink-0 items-center justify-center">
        <span v-if="state === 'running' || state === 'queued'" class="relative inline-flex size-6 items-center justify-center">
          <!-- only the arc turns, around its own centre: rotating the whole
               <svg> as a composited layer drew the arc off the track -->
          <svg width="24" height="24" viewBox="0 0 24 24" class="absolute inset-0" aria-hidden="true">
            <circle cx="12" cy="12" :r="R" fill="none" stroke="var(--ui-border-accented)" stroke-width="2" />
            <circle
              v-if="state === 'running'"
              cx="12" cy="12" :r="R" fill="none" stroke="var(--ui-text-muted)" stroke-width="2" stroke-linecap="round"
              :stroke-dasharray="`${C * 0.28} ${C * 0.72}`"
              class="origin-center animate-spin [transform-box:fill-box] [animation-duration:1.1s]"
            />
          </svg>
          <span class="relative size-1.5 rounded-full" :style="{ background: dot ?? 'var(--ui-text-dimmed)' }"></span>
        </span>
        <span v-else-if="state === 'done'" class="flex size-5.5 items-center justify-center rounded-full bg-success text-white animate-[pop-in_300ms_cubic-bezier(0.23,1,0.32,1)_both]">
          <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="3.5" stroke-linecap="round" stroke-linejoin="round"><path d="M20 6L9 17l-5-5" /></svg>
        </span>
        <span v-else-if="state === 'failed'" class="flex size-5.5 items-center justify-center rounded-full bg-error text-white animate-[pop-in_300ms_cubic-bezier(0.23,1,0.32,1)_both]">
          <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="3.5" stroke-linecap="round"><path d="M18 6L6 18M6 6l12 12" /></svg>
        </span>
        <span v-else class="flex size-5.5 items-center justify-center rounded-full bg-accented text-muted">
          <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="3.5" stroke-linecap="round"><path d="M6 12h12" /></svg>
        </span>
      </span>

      <!-- an open row shows the whole title; a closed one keeps to one line -->
      <span class="flex min-w-0 flex-1 flex-col">
        <span class="text-[13px] leading-snug font-medium text-highlighted" :class="open ? 'break-words' : 'truncate'" :title="open ? undefined : label"><InlineText :text="label" /></span>
        <!-- phones put the detail on its own line, wider screens after the meta -->
        <span v-if="meta || detail" class="mt-0.5 flex min-w-0 flex-wrap items-center gap-x-1.5 text-[12px] leading-snug text-muted sm:flex-nowrap">
          <span v-if="metaDot" aria-hidden="true" class="size-1.5 shrink-0 rounded-full" :style="{ background: metaDot }"></span>
          <span v-if="meta" class="shrink-0 tabular-nums">{{ meta }}</span>
          <template v-if="detail && !open">
            <span v-if="meta" aria-hidden="true" class="shrink-0 text-dimmed max-sm:hidden">·</span>
            <Transition name="tr-detail" mode="out-in">
              <span
                :key="detail"
                class="min-w-0 truncate max-sm:basis-full"
                :class="{ 'text-error': detailTone === 'error', 'text-toned': detailTone === 'live' }"
                :title="detail"
              ><InlineText :text="detail" /></span>
            </Transition>
          </template>
        </span>
      </span>
      <!-- "done" and "failed" are already said by the check or the cross: their pill is for screen readers only -->
      <span v-if="pill && (state === 'done' || state === 'failed')" class="sr-only">{{ pill }}</span>
      <span
        v-else-if="pill"
        class="inline-flex h-5.5 shrink-0 items-center rounded-full px-2 text-[11.5px] font-medium"
        :class="{
          'bg-success/10 text-success': state === 'done',
          'bg-error/10 text-error': state === 'failed',
          'bg-accented text-muted': state === 'queued' || state === 'cancelled',
          'bg-primary/10 text-primary': state === 'running',
        }"
      >{{ pill }}</span>
      <span aria-hidden="true" class="-ml-1 flex size-7 shrink-0 items-center justify-center rounded-full text-dimmed">
        <svg
          width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"
          class="transition-transform duration-200" :class="open && 'rotate-180'"
        ><path d="M6 9l6 6 6-6" /></svg>
      </span>
    </button>

    <!-- detail panel: grid rows 0fr -> 1fr animates the height -->
    <div
      class="grid transition-[grid-template-rows,opacity] duration-200 ease-[cubic-bezier(0.23,1,0.32,1)]"
      :class="open ? 'grid-rows-[1fr] opacity-100' : 'grid-rows-[0fr] opacity-0'"
    >
      <div class="overflow-hidden">
        <div v-if="open" class="mb-2.5 grid grid-cols-[24px_minmax(0,1fr)] gap-2.5 px-2.5">
          <span aria-hidden="true" class="mx-auto h-full w-px bg-(--ui-border)"></span>
          <div class="flex min-w-0 flex-col gap-2 text-[12.5px] text-toned">
            <slot />
          </div>
        </div>
      </div>
    </div>
  </div>
</template>

<style>
/* a running task's latest step slides in under the previous one */
.tr-detail-enter-active, .tr-detail-leave-active { transition: opacity 160ms ease, transform 160ms ease; }
.tr-detail-enter-from { opacity: 0; transform: translateY(4px); }
.tr-detail-leave-to { opacity: 0; transform: translateY(-4px); }
@media (prefers-reduced-motion: reduce) {
  .tr-detail-enter-active, .tr-detail-leave-active { transition: none; }
}
@keyframes pop-in {
  from { transform: scale(0.6); opacity: 0; }
  to { transform: scale(1); opacity: 1; }
}
</style>
