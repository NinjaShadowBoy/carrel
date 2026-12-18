import { effectScope, getCurrentInstance, onBeforeUnmount, ref, watch, type EffectScope } from 'vue'
import { useJobsStore } from '~/stores/jobs'

const now = ref(Date.now())
let consumers = 0
let timer: ReturnType<typeof setInterval> | null = null
let scope: EffectScope | null = null
let watchedStore: ReturnType<typeof useJobsStore> | null = null

function startTimer() {
  if (timer) return
  now.value = Date.now()
  timer = setInterval(() => {
    now.value = Date.now()
  }, 1000)
}

function stopTimer() {
  if (!timer) return
  clearInterval(timer)
  timer = null
}

function ensureWatcher() {
  const jobsStore = useJobsStore()
  if (scope && watchedStore === jobsStore) return
  if (scope) {
    scope.stop()
    scope = null
  }
  stopTimer()
  watchedStore = jobsStore
  scope = effectScope(true)
  scope.run(() => {
    watch(
      () => jobsStore.activeJobs.length > 0,
      (hasActive) => {
        if (consumers > 0 && hasActive) startTimer()
        else stopTimer()
      },
      { immediate: true },
    )
  })
}

function teardownIfIdle() {
  if (consumers > 0) return
  stopTimer()
  if (scope) {
    scope.stop()
    scope = null
  }
  watchedStore = null
}

/** Shared 1 s clock ref that ticks only while at least one consumer is mounted and a job is active. */
export function useNow(_ms = 1000) {
  consumers++
  now.value = Date.now()
  ensureWatcher()
  if (useJobsStore().activeJobs.length > 0) startTimer()

  if (getCurrentInstance()) {
    onBeforeUnmount(() => {
      consumers = Math.max(0, consumers - 1)
      teardownIfIdle()
    })
  }
  return now
}
