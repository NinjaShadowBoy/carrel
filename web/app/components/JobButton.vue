<script setup lang="ts">
// A button that starts an agent job and, while that job runs, shows its state
// (spinner, elapsed time). Clicking it while running opens the job in the drawer.
// `variant` keeps the old space-separated vocabulary: primary, quiet/ghost,
// small, big.
import { computed } from 'vue'
import Icon from './Icon.vue'
import type { IconName } from './icons'
import type { Job } from '../api/types'
import { isActive, openDrawer } from '../stores/jobs'
import { elapsed, fmtClock } from '../lib/format'
import { useNow } from '../lib/now'

const props = withDefaults(
  defineProps<{
    job?: Job | null
    label: string
    runningLabel?: string
    icon?: IconName
    variant?: string
    disabled?: boolean
  }>(),
  { job: null, runningLabel: undefined, icon: undefined, variant: '', disabled: false },
)
const emit = defineEmits<{ start: [] }>()
const now = useNow(1000)
const running = computed(() => !!props.job && isActive(props.job))
const time = computed(() => {
  void now.value
  return props.job ? fmtClock(elapsed(props.job.started ?? props.job.created)) : ''
})
const has = (w: string) => props.variant.split(/\s+/).includes(w)
const look = computed(() => {
  if (running.value) return { color: 'primary' as const, variant: 'soft' as const }
  if (has('primary')) return { color: 'primary' as const, variant: 'solid' as const }
  if (has('quiet') || has('ghost')) return { color: 'neutral' as const, variant: 'ghost' as const }
  return { color: 'neutral' as const, variant: 'outline' as const }
})
const size = computed(() => (has('small') ? 'sm' : has('big') ? 'lg' : 'md'))

function click() {
  if (running.value && props.job) openDrawer(props.job.id)
  else emit('start')
}
</script>

<template>
  <UButton
    :color="look.color"
    :variant="look.variant"
    :size="size"
    :loading="running"
    :disabled="disabled && !running"
    :aria-busy="running"
    @click="click"
  >
    <template v-if="running">
      <span>{{ runningLabel ?? $t('jobs.working') }}</span>
      <span class="text-xs tabular-nums opacity-80">{{ time }}</span>
    </template>
    <template v-else>
      <Icon v-if="icon" :name="icon" class="size-4" />
      <span>{{ label }}</span>
    </template>
  </UButton>
</template>
