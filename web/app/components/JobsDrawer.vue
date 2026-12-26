<script setup lang="ts">
import InlineText from '~/components/ui/InlineText.vue'
// The jobs drawer: what runs now, what waits for a free slot, and what
// finished today and before. A closed row already says what matters (the
// AI's latest step, why it waits, the error or the result); opening it shows
// the log and the actions.
import { computed, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import JobLog from './JobLog.vue'
import ResumeJob from './ResumeJob.vue'
import ProviderIcon from './ProviderIcon.vue'
import ButlerSpot from './ButlerSpot.vue'
import ButlerNote from './ButlerNote.vue'
import { actForJob } from '../lib/butlerActs'
import { openReport } from '../stores/report'
import TaskRow from './ui/TaskRow.vue'
import type { Job } from '../api/types'
import { api, ApiError } from '../api/client'
import { confirmDependents } from '../stores/confirm'
import { reportError, toast } from '../stores/toasts'
import { cancelJob, drawerOpen, focusedJob, isActive, jobList, jobTarget, loadLog, logs, useJobsStore } from '../stores/jobs'
import { canStart } from '../stores/app'
import { courseColor, courseShort } from '../stores/library'
import { elapsed, fmtClock, fmtRelative } from '../lib/format'
import { useNow } from '../lib/now'
import { useResizable } from '../composables/useResizable'

const jobsResize = useResizable({
  storageKey: 'carrel.jobs.width',
  defaultSize: 440,
  min: 320,
  max: () => (typeof window !== 'undefined' ? Math.min(920, Math.round(window.innerWidth * 0.9)) : 800),
  axis: 'horizontal',
  direction: -1,
})

watch(
  () => jobsResize.size.value,
  (w) => {
    if (typeof document !== 'undefined') {
      document.documentElement.style.setProperty('--jobs-w', `${w}px`)
    }
  },
  { immediate: true },
)

const { t } = useI18n()
const router = useRouter()
const jobsStore = useJobsStore()
const now = useNow(1000)

async function removeJob(j: Job) {
  const snap = jobsStore.removeLocalJob(j.id)
  try {
    try {
      await api.deleteJob(j.id, false)
    } catch (e) {
      if (e instanceof ApiError && e.code === 'HAS_DEPENDENTS' && e.dependents?.length) {
        jobsStore.restoreLocalJob(snap)
        if (!(await confirmDependents(j.title, e))) return
        await api.deleteJob(j.id, true)
      } else {
        throw e
      }
    }
    toast({ kind: 'ok', title: t('lifecycle.deletedToast', { label: j.title }) })
  } catch (e) {
    jobsStore.restoreLocalJob(snap)
    reportError(e)
  }
}
const open = ref<Set<string>>(new Set())
// v-model for the slide-over (drawerOpen is a store ref)
const isOpen = computed({ get: () => drawerOpen.value, set: (v: boolean) => (drawerOpen.value = v) })

const running = computed(() => jobList.value.filter((j) => j.status === 'running'))
const waiting = computed(() => jobList.value.filter((j) => j.status === 'queued'))
const finished = computed(() => jobList.value.filter((j) => !isActive(j)).slice(0, 30))
const today = computed(() => {
  const start = new Date()
  start.setHours(0, 0, 0, 0)
  return start.getTime()
})
const isToday = (j: Job) => new Date(j.finished ?? j.created).getTime() >= today.value
const groups = computed(() => [
  { k: 'running', label: t('jobs.running'), list: running.value },
  { k: 'waiting', label: t('jobs.waiting'), list: waiting.value },
  { k: 'today', label: t('jobs.today'), list: finished.value.filter(isToday) },
  { k: 'earlier', label: t('jobs.earlier'), list: finished.value.filter((j) => !isToday(j)) },
])
const summary = computed(() => {
  const parts = [t('jobs.nRunning', running.value.length)]
  if (waiting.value.length) parts.push(t('jobs.nWaiting', waiting.value.length))
  return parts.join(' · ')
})

// AI tasks that stopped can run again; set-up jobs (tools.*) are started
// again from their own button.
const resumable = (j: Job) =>
  (j.status === 'failed' || j.status === 'cancelled') && !j.type.startsWith('tools.') && canStart(j.type)

const firstLine = (s: string) => s.trim().split('\n')[0]
/** The AI's latest step, from the live log. */
function lastStep(j: Job): string {
  const ls = logs[j.id] ?? []
  for (let i = ls.length - 1; i >= 0; i--) {
    if (ls[i].kind !== 'error' && ls[i].text.trim()) return firstLine(ls[i].text)
  }
  return ''
}
function detail(j: Job): { text: string; tone: 'muted' | 'live' | 'error' } | null {
  switch (j.status) {
    case 'running':
      return { text: lastStep(j) || t('jobs.working'), tone: 'live' }
    case 'queued':
      return { text: t('jobs.queuedHint'), tone: 'muted' }
    case 'failed':
      return j.error ? { text: firstLine(j.error), tone: 'error' } : null
    case 'done':
      return j.result?.summary ? { text: firstLine(j.result.summary), tone: 'muted' } : null
    default:
      return null
  }
}

function dur(j: Job) {
  void now.value
  return fmtClock(elapsed(j.started ?? j.created, isActive(j) ? null : j.finished))
}
/** Active: how long it has run (or waited). Finished: when. */
function meta(j: Job) {
  void now.value
  return `${courseShort(j.course)} · ${isActive(j) ? dur(j) : fmtRelative(j.finished ?? j.created)}`
}

function toggle(j: Job) {
  const s = new Set(open.value)
  if (s.has(j.id)) s.delete(j.id)
  else {
    s.add(j.id)
    void loadLog(j.id)
  }
  open.value = s
}

function go(j: Job) {
  const to = jobTarget(j)
  if (to) {
    void router.push(to)
    drawerOpen.value = false
  }
}

// running rows show their latest step: fetch the logs the stream has not
// filled yet
watch(isOpen, (o) => {
  if (!o) return
  for (const j of running.value) if (!logs[j.id]) void loadLog(j.id)
})

watch(focusedJob, (jid) => {
  if (!jid) return
  const s = new Set(open.value)
  s.add(jid)
  open.value = s
  void loadLog(jid)
  focusedJob.value = null
})
</script>

<template>
  <USlideover
    v-model:open="isOpen"
    side="right"
    :title="t('jobs.title')"
    :description="jobList.length ? summary : undefined"
    :ui="{ content: 'max-w-full sm:max-w-none w-[min(100vw,var(--jobs-w,440px))]', header: 'sm:px-5', title: 'serif text-2xl tracking-tight', body: 'bg-[var(--bg)] px-4 pt-4 pb-10 sm:px-5 sm:pt-4 sm:pb-10' }"
  >
    <template #body>
      <div
        class="jobs-resize-handle"
        :class="{ 'is-dragging': jobsResize.dragging.value }"
        role="separator"
        aria-orientation="vertical"
        :aria-valuenow="jobsResize.size.value"
        :aria-valuemin="320"
        tabindex="0"
        :aria-label="t('jobs.resizeDrawer')"
        @pointerdown="jobsResize.onPointerDown"
        @dblclick="jobsResize.reset"
        @keydown="jobsResize.onKeydown"
      />
      <div id="jobs-drawer">
        <div v-if="finished.length" class="mb-2 flex justify-end">
          <UButton size="xs" variant="ghost" color="neutral" icon="i-lucide-trash-2" @click="jobsStore.clearFinished()">
            {{ t('lifecycle.clearFinishedJobs') }}
          </UButton>
        </div>
        <ButlerNote v-if="running[0]" :job="running[0].type" :says="t(`butler.work.${actForJob(running[0].type)}`)" class="mb-4" />
        <UEmpty v-if="!jobList.length" :title="t('jobs.emptyTitle')" :description="t('jobs.none')" class="mt-6">
          <template #leading><ButlerSpot act="sleep" :size="128" icon="i-lucide-list-checks" /></template>
        </UEmpty>
        <template v-for="group in groups" :key="group.k">
          <section v-if="group.list.length" class="mt-5 first:mt-1">
            <h3 class="mb-2 flex items-center gap-2 text-sm font-semibold text-default">
              {{ group.label }}<span class="rounded-full bg-elevated px-2 text-xs text-muted tabular-nums">{{ group.list.length }}</span>
            </h3>
            <TransitionGroup tag="div" name="job" class="overflow-hidden rounded-xl bg-default ring ring-default shadow-xs">
              <TaskRow
                v-for="j in group.list"
                :key="j.id"
                :state="j.status"
                :label="j.title"
                :meta="meta(j)"
                :dot="courseColor(j.course) ?? undefined"
                :meta-dot="courseColor(j.course) ?? undefined"
                :detail="detail(j)?.text"
                :detail-tone="detail(j)?.tone"
                :pill="j.status === 'failed' || j.status === 'cancelled' || j.status === 'done' ? t(`jobs.status.${j.status}`) : undefined"
                :open="open.has(j.id)"
                @toggle="toggle(j)"
              >
                <p v-if="j.result?.summary" class="m-0 leading-relaxed text-default"><InlineText :text="j.result.summary" /></p>
                <p v-if="j.error" class="m-0 text-error"><InlineText :text="j.error" /></p>
                <JobLog :job="j" />
                <div class="flex flex-wrap items-center gap-1.5">
                  <UButton v-if="isActive(j)" size="xs" color="error" variant="soft" icon="i-lucide-square" @click="cancelJob(j.id)">{{ t('jobs.cancel') }}</UButton>
                  <UButton v-if="j.status === 'done' && jobTarget(j)" size="xs" trailing-icon="i-lucide-arrow-right" @click="go(j)">{{ t('jobs.open') }}</UButton>
                  <ResumeJob v-if="resumable(j)" :job="j" />
                  <UButton v-if="j.status === 'failed'" size="xs" variant="ghost" icon="i-lucide-message-square-warning" @click="openReport(j.id)">{{ t('report.thisTask') }}</UButton>
                  <UButton v-if="!isActive(j)" size="xs" variant="ghost" color="neutral" icon="i-lucide-trash-2" :aria-label="t('lifecycle.deleteJob')" @click="removeJob(j)">{{ t('lifecycle.delete') }}</UButton>
                  <span class="ms-auto text-xs text-muted tabular-nums break-all">
                    <template v-if="!isActive(j)">{{ t('jobs.took', { d: dur(j) }) }} · </template><ProviderIcon :provider="j.provider" :size="12" class="me-1 -mt-px" />{{ j.provider }}<template v-if="j.model"> · {{ j.model }}</template><template v-if="j.effort"> · {{ j.effort }}</template>
                  </span>
                </div>
              </TaskRow>
            </TransitionGroup>
          </section>
        </template>
      </div>
    </template>
  </USlideover>
</template>

<style scoped>
.jobs-resize-handle {
  position: absolute;
  top: 0;
  bottom: 0;
  left: -3px;
  width: 7px;
  cursor: col-resize;
  z-index: 30;
  touch-action: none;
}
.jobs-resize-handle::after {
  content: '';
  position: absolute;
  top: 0;
  bottom: 0;
  left: 3px;
  width: 2px;
  background: transparent;
  transition: background-color 120ms ease;
}
.jobs-resize-handle:hover::after,
.jobs-resize-handle:focus-visible::after,
.jobs-resize-handle.is-dragging::after {
  background: var(--primary);
}
.jobs-resize-handle:focus-visible { outline: none; }
/* rows slide between groups as a task starts or finishes */
.job-enter-active, .job-leave-active { transition: opacity 220ms ease, transform 220ms cubic-bezier(0.23, 1, 0.32, 1); }
.job-enter-from { opacity: 0; transform: translateY(-6px); }
.job-leave-to { opacity: 0; }
.job-move { transition: transform 220ms cubic-bezier(0.23, 1, 0.32, 1); }
@media (prefers-reduced-motion: reduce) {
  .job-enter-active, .job-leave-active, .job-move { transition: none; }
}
</style>
