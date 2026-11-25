<script setup lang="ts">
// Live log of a job (GET /jobs/:jid, then job.log events).
import { computed, nextTick, onMounted, ref, watch } from 'vue'
import type { Job } from '../api/types'
import { loadLog, logs } from '../stores/jobs'
import { fmtUsage } from '../lib/format'
import CopyButton from './ui/CopyButton.vue'

const props = withDefaults(defineProps<{ job: Job; tail?: number; compact?: boolean }>(), { tail: 200, compact: false })
const box = ref<HTMLElement | null>(null)
const lines = computed(() => (logs[props.job.id] ?? []).slice(-props.tail))
const usage = computed(() => (props.job.usage ? fmtUsage(props.job.usage) : ''))
const copyText = computed(() => lines.value.map((l) => `${l.kind === 'tool' ? '› ' : l.kind === 'error' ? '! ' : l.kind === 'info' ? '· ' : ''}${l.text}`).join('\n'))

onMounted(() => {
  if (!logs[props.job.id]) void loadLog(props.job.id)
})
watch(
  () => lines.value.length,
  async () => {
    await nextTick()
    if (box.value) box.value.scrollTop = box.value.scrollHeight
  },
)
</script>

<template>
  <p v-if="usage" class="usage">{{ usage }}</p>
  <div v-if="lines.length" class="log-head"><span class="sr-only">{{ $t('jobs.log') }}</span><CopyButton :text="copyText" :label="$t('ux.copyLog')" /></div>
  <ol ref="box" class="log" :class="{ compact }" aria-live="polite" :aria-label="$t('jobs.log')">
    <li v-if="!lines.length" class="muted">{{ $t('jobs.noLog') }}</li>
    <li v-for="(l, i) in lines" :key="i" :class="l.kind">
      <span class="k" aria-hidden="true">{{ l.kind === 'tool' ? '›' : l.kind === 'error' ? '!' : l.kind === 'info' ? '·' : '' }}</span>
      <span class="tx">{{ l.text }}</span>
    </li>
  </ol>
</template>

<style scoped>
.usage { margin: 0 0 6px; font: 12px/1.5 var(--mono); color: var(--muted); }
.log-head { display: flex; justify-content: flex-end; margin: 0 0 2px; }
.log {
  list-style: none; margin: 0 0 10px; padding: 8px 10px;
  max-height: 220px; overflow-y: auto;
  background: var(--surface-2); border-radius: var(--radius-s);
  font: 12px/1.5 var(--mono); color: var(--ink-2);
}
.log.compact { max-height: 96px; background: transparent; padding: 0; margin: 0; }
.log li { display: flex; gap: 6px; }
.log .k { width: 8px; flex: none; color: var(--muted); }
.log .tx { white-space: pre-wrap; overflow-wrap: anywhere; }
.log .tool { color: var(--muted); }
.log .error { color: var(--bad); }
.log .text .tx { font-family: var(--serif); font-size: 13px; color: var(--ink); }
</style>
