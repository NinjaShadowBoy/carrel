<script setup lang="ts">
import InlineText from '~/components/ui/InlineText.vue'
// Persistent 36 px editorial task strip rendered only when a job is active
// (or during an 8 s completion grace banner). Zero v-html, zero extra deps.
import { computed, onBeforeUnmount, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import type { Job } from '~/api/types'
import { useAppStore } from '~/stores/app'
import {
  isActive,
  jobTarget,
  lastStep,
  latestFailover,
  liveUsage,
  loadLog,
  logs,
  onJob,
  openDrawer,
  useJobsStore,
} from '~/stores/jobs'
import { courseColor } from '~/stores/library'
import { elapsed, fmtClock, fmtCompact } from '~/lib/format'
import { useNow } from '~/lib/now'
import { useResizable } from '~/composables/useResizable'
import ProviderIcon from './ProviderIcon.vue'
import ButlerSpot from './ButlerSpot.vue'
import JobLog from './JobLog.vue'

const dockResize = useResizable({
  storageKey: 'carrel.taskDock.height',
  defaultSize: 220,
  min: 110,
  max: () => (typeof window !== 'undefined' ? Math.min(620, Math.round(window.innerHeight * 0.7)) : 500),
  axis: 'vertical',
  direction: 1,
})

const { t } = useI18n()
const appStore = useAppStore()
const jobsStore = useJobsStore()
const now = useNow(1000)

const selectedId = ref<string | null>(null)
const dockOpen = ref(false)
const graceJob = ref<Job | null>(null)
let graceTimer: ReturnType<typeof setTimeout> | null = null

function clearGrace() {
  if (graceTimer) {
    clearTimeout(graceTimer)
    graceTimer = null
  }
  graceJob.value = null
}

onJob((job, prev) => {
  if (prev && isActive(prev) && job.status === 'done') {
    clearGrace()
    graceJob.value = job
    graceTimer = setTimeout(() => {
      graceJob.value = null
      graceTimer = null
    }, 8000)
  }
})

onBeforeUnmount(clearGrace)

const activeList = computed(() => {
  const running = jobsStore.activeJobs.filter((j) => j.status === 'running')
  const queued = jobsStore.activeJobs.filter((j) => j.status === 'queued')
  return [...running, ...queued]
})
const queuedCount = computed(() => jobsStore.activeJobs.filter((j) => j.status === 'queued').length)

const currentJob = computed<Job | null>(() => {
  const list = activeList.value
  if (!list.length) return null
  if (selectedId.value) {
    const found = list.find((j) => j.id === selectedId.value)
    if (found) return found
  }
  return list[0] ?? null
})

const currentIndex = computed(() => {
  const cur = currentJob.value
  if (!cur) return 0
  const idx = activeList.value.findIndex((j) => j.id === cur.id)
  return idx >= 0 ? idx : 0
})

watch(
  () => activeList.value.length,
  (len) => {
    if (len === 0) dockOpen.value = false
    else clearGrace()
  },
)

watch(
  () => currentJob.value?.id,
  (jid) => {
    if (jid && dockOpen.value && !logs[jid]) void loadLog(jid)
  },
)

function cycleJob() {
  const list = activeList.value
  if (list.length <= 1) return
  const next = list[(currentIndex.value + 1) % list.length]!
  selectedId.value = next.id
}

function toggleDock() {
  dockOpen.value = !dockOpen.value
  const jid = currentJob.value?.id
  if (dockOpen.value && jid && !logs[jid]) void loadLog(jid)
}

const failover = computed(() => (currentJob.value ? latestFailover(currentJob.value.id) : null))
const displayProvider = computed(() => failover.value?.to_provider || currentJob.value?.provider || '')
const displayModel = computed(() => failover.value?.to_model || currentJob.value?.model || '')
const stepText = computed(() => {
  const j = currentJob.value
  if (!j) return ''
  return lastStep(j.id) || (j.status === 'queued' ? t('jobs.queuedHint') : t('jobs.working'))
})

const liveElapsed = computed(() => {
  const j = currentJob.value
  if (!j) return '0:00'
  void now.value
  const u = liveUsage[j.id]
  if (u?.elapsed_ms !== undefined && u.elapsed_ms >= 0) return fmtClock(u.elapsed_ms)
  return fmtClock(elapsed(j.started ?? j.created, null))
})

const liveTokens = computed(() => {
  const j = currentJob.value
  if (!j) return null
  const u = liveUsage[j.id]
  const input = u?.input_tokens ?? j.usage?.input_tokens
  const output = u?.output_tokens ?? j.usage?.output_tokens
  if (input === undefined && output === undefined) return null
  return { input: input ?? 0, output: output ?? 0 }
})

const currentTarget = computed(() => (currentJob.value ? jobTarget(currentJob.value) : null))
const graceTarget = computed(() => (graceJob.value ? jobTarget(graceJob.value) : null))
const visible = computed(() => !!currentJob.value || !!graceJob.value)
</script>

<template>
  <section
    v-if="visible"
    class="task-bar-wrap noprint"
    role="status"
    aria-live="polite"
    :aria-label="t('jobs.barLabel')"
  >
    <div v-if="currentJob" class="task-bar">
      <span
        class="tb-dot"
        :style="{ background: courseColor(currentJob.course) || 'var(--primary)' }"
        aria-hidden="true"
      />
      <ButlerSpot bust :size="32" class="tb-butler" :job="currentJob.status === 'running' ? currentJob.type : null">
        <UIcon
          :name="currentJob.status === 'running' ? 'i-lucide-loader-circle' : 'i-lucide-clock'"
          class="size-3.5 shrink-0 tb-spin-icon"
          :class="{ 'animate-spin motion-reduce:animate-none': currentJob.status === 'running' }"
          aria-hidden="true"
        />
      </ButlerSpot>
      <span class="tb-title"><InlineText :text="currentJob.title" /></span>

      <span class="tb-prov" :class="{ failover: !!failover }">
        <ProviderIcon :provider="displayProvider" :size="12" />
        <span class="tb-prov-name">{{ displayProvider }}</span>
        <template v-if="displayModel">
          <span aria-hidden="true">·</span>
          <span class="tb-prov-model">{{ displayModel }}</span>
        </template>
      </span>

      <Transition name="tb-step" mode="out-in">
        <span :key="stepText" class="tb-step"><InlineText :text="stepText" /></span>
      </Transition>

      <div class="tb-right">
        <span class="tb-metrics tabular-nums">
          <span>{{ liveElapsed }}</span>
          <template v-if="liveTokens">
            <span aria-hidden="true">·</span>
            <span>{{ t('jobs.tokensIn', { n: fmtCompact(liveTokens.input) }) }}</span>
            <span>{{ t('jobs.tokensOut', { n: fmtCompact(liveTokens.output) }) }}</span>
          </template>
        </span>

        <button
          v-if="activeList.length > 1"
          type="button"
          class="tb-pill tabular-nums"
          :title="t('jobs.openDrawer')"
          @click="cycleJob"
        >
          {{ currentIndex + 1 }}/{{ activeList.length }}
          <template v-if="queuedCount"> · {{ t('jobs.queuedCount', { n: queuedCount }) }}</template>
        </button>

        <UButton
          v-if="currentTarget"
          :to="currentTarget"
          size="xs"
          variant="ghost"
          color="neutral"
          trailing-icon="i-lucide-arrow-right"
          class="tb-btn"
        >
          {{ t('jobs.open') }}
        </UButton>

        <UButton
          v-if="appStore.canStudy"
          size="xs"
          variant="soft"
          color="error"
          icon="i-lucide-square"
          class="tb-btn"
          :aria-label="t('jobs.stop')"
          @click="jobsStore.cancelJob(currentJob.id)"
        >
          <span class="hidden sm:inline">{{ t('jobs.stop') }}</span>
        </UButton>

        <UButton
          size="xs"
          variant="ghost"
          color="neutral"
          square
          :icon="dockOpen ? 'i-lucide-chevron-up' : 'i-lucide-chevron-down'"
          :aria-expanded="dockOpen"
          :aria-label="dockOpen ? t('jobs.collapse') : t('jobs.expand')"
          class="tb-btn"
          @click="toggleDock"
        />
      </div>
    </div>

    <div v-else-if="graceJob" class="task-bar grace">
      <ButlerSpot bust act="cheer" :size="32" class="tb-butler">
        <UIcon name="i-lucide-check-circle-2" class="size-3.5 shrink-0 tb-ok-ico" aria-hidden="true" />
      </ButlerSpot>
      <span class="tb-title"><InlineText :text="graceJob.title" /></span>
      <span v-if="graceJob.result?.summary" class="tb-step"><InlineText :text="graceJob.result.summary" /></span>
      <div class="tb-right">
        <UButton
          v-if="graceTarget"
          :to="graceTarget"
          size="xs"
          variant="soft"
          color="success"
          trailing-icon="i-lucide-arrow-right"
          class="tb-btn"
          @click="clearGrace"
        >
          {{ t('jobs.doneOpen') }}
        </UButton>
        <UButton
          size="xs"
          variant="ghost"
          color="neutral"
          square
          icon="i-lucide-x"
          :aria-label="t('jobs.dismiss')"
          class="tb-btn"
          @click="clearGrace"
        />
      </div>
    </div>

    <Transition name="dock">
    <div
      v-if="currentJob && dockOpen"
      class="task-dock"
      :style="{ height: `${dockResize.size.value}px`, '--job-log-max-h': `${Math.max(72, dockResize.size.value - 44)}px` }"
    >
      <div class="task-dock-head">
        <span class="small muted">{{ t('jobs.log') }}</span>
        <UButton
          size="xs"
          variant="ghost"
          color="neutral"
          icon="i-lucide-panel-right-open"
          @click="openDrawer(currentJob.id)"
        >
          {{ t('jobs.openDrawer') }}
        </UButton>
      </div>
      <div class="task-dock-body">
        <JobLog :job="currentJob" :tail="200" />
      </div>
      <div
        class="task-dock-resize"
        :class="{ 'is-dragging': dockResize.dragging.value }"
        role="separator"
        aria-orientation="horizontal"
        :aria-valuenow="dockResize.size.value"
        :aria-valuemin="110"
        tabindex="0"
        :aria-label="t('jobs.resizeLog')"
        @pointerdown="dockResize.onPointerDown"
        @dblclick="dockResize.reset"
        @keydown="dockResize.onKeydown"
      />
    </div>
    </Transition>
  </section>
</template>

<style scoped>
.task-bar-wrap {
  border-bottom: 1px solid var(--rule);
  background: var(--surface);
  color: var(--ink);
  --job-log-max-h: 196px;
}
.task-bar {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 4px 8px;
  min-height: 42px;
  height: auto;
  padding: 6px var(--gutter);
  font-size: var(--fs-xs);
  line-height: 1.3;
}
.task-bar.grace {
  background: var(--ok-soft);
  color: var(--ok);
}
.tb-dot {
  width: 7px;
  height: 7px;
  border-radius: 999px;
  flex: none;
}
.tb-butler { margin-block: -2px; }
.tb-spin-icon { color: var(--primary); }
.tb-ok-ico { color: var(--ok); }
.tb-title {
  font-weight: 600;
  color: var(--ink);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  min-width: 0;
  max-width: 22ch;
  flex: 0 1 auto;
}
.tb-prov {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 2px 7px;
  border-radius: 999px;
  background: var(--surface-2);
  color: var(--ink-2);
  font-family: var(--mono);
  font-size: 11px;
  white-space: nowrap;
  flex: none;
}
.tb-prov.failover {
  background: var(--warn-soft);
  color: var(--warn);
}
.tb-prov-model {
  max-width: 16ch;
  overflow: hidden;
  text-overflow: ellipsis;
}
.tb-step {
  flex: 1 1 auto;
  min-width: 0;
  color: var(--muted);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;

}
.task-bar.grace .tb-step { color: var(--ink-2); }
.tb-right {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  margin-left: auto;
  flex: none;
}
.tb-metrics {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  color: var(--muted);
  font-family: var(--mono);
  font-size: 11px;
  white-space: nowrap;
}
.tb-pill {
  min-height: 26px;
  padding: 3px 9px;
  border: 1px solid var(--rule);
  border-radius: 999px;
  background: var(--surface-2);
  color: var(--ink-2);
  font-size: 11px;
  font-weight: 500;
  cursor: pointer;
  white-space: nowrap;
}
.tb-pill:is(:hover, :focus-visible) { border-color: var(--primary-line); background: var(--primary-soft); color: var(--ink); }
.tb-btn { flex: none; }
.task-dock {
  position: relative;
  display: flex;
  flex-direction: column;
  border-top: 1px solid var(--rule);
  background: var(--surface);
  padding: 6px var(--gutter) 12px;
}
.task-dock-resize {
  position: absolute;
  left: 0;
  right: 0;
  bottom: -3px;
  height: 7px;
  cursor: row-resize;
  z-index: 20;
  touch-action: none;
}
.task-dock-resize::after {
  content: '';
  position: absolute;
  left: 0;
  right: 0;
  top: 3px;
  height: 2px;
  background: transparent;
  transition: background-color 120ms ease;
}
.task-dock-resize:hover::after,
.task-dock-resize:focus-visible::after,
.task-dock-resize.is-dragging::after {
  background: var(--primary);
}
.task-dock-resize:focus-visible { outline: none; }
.task-dock-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: 4px;
}
.task-dock-body {
  min-height: 0;
  overflow: hidden;
}
@media (prefers-reduced-motion: no-preference) {
  .tb-step-enter-active, .tb-step-leave-active, .dock-enter-active, .dock-leave-active {
    transition: opacity 100ms ease, transform 100ms ease;
  }
  .tb-step-enter-from, .tb-step-leave-to { opacity: 0; transform: translateY(2px); }
  .dock-enter-from, .dock-leave-to { opacity: 0; transform: translateY(-6px); }
}
@media (max-width: 860px) {
  .tb-prov,
  .tb-step { display: none; }
  .tb-title { max-width: 24ch; }
}
@media (max-width: 560px) {
  .task-bar { gap: 4px 6px; padding-inline: 10px; }
  .tb-metrics { display: none; }
  .tb-title { flex: 1 1 100px; max-width: none; }
  .tb-right { gap: 4px; }
}
@media (prefers-reduced-motion: reduce) {
  .tb-step { animation: none; }
}
</style>
