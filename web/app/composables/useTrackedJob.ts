import { computed, ref } from 'vue'
import type { Job } from '../api/types'
import { api } from '../api/client'
import { isActive, jobs, logs, onJob, trackJob } from '../stores/jobs'

export function useTrackedJob(opts: { onComplete?: (job: Job) => void } = {}) {
  const id = ref<string | null>(null)
  const job = computed(() => (id.value ? jobs[id.value] : undefined))
  const active = computed(() => !!job.value && isActive(job.value))
  const lastStep = computed(() => {
    const entries = id.value ? logs[id.value] : undefined
    return entries?.length ? entries[entries.length - 1].text : ''
  })
  const error = computed(() => (job.value?.status === 'failed' ? job.value.error ?? '' : ''))

  function track(next: Job) {
    id.value = next.id
    trackJob(next)
  }
  async function cancel() {
    if (id.value) await api.cancelJob(id.value)
  }
  function attachActive(predicate: (job: Job) => boolean): Job | undefined {
    const found = Object.values(jobs).find((candidate) => isActive(candidate) && predicate(candidate))
    if (found) id.value = found.id
    return found
  }

  onJob((next, prev) => {
    if (next.id === id.value && prev && isActive(prev) && !isActive(next)) opts.onComplete?.(next)
  })

  return { id, job, active, lastStep, error, track, cancel, attachActive }
}
