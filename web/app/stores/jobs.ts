import { defineStore } from 'pinia'
import { computed, getCurrentInstance, onBeforeUnmount, reactive, ref } from 'vue'
import type { RouteLocationRaw } from 'vue-router'
import { api, EVENTS_URL } from '~/api/client'
import type { ChangedWhat, Job, JobLogEntry, JobType, ServerEvent } from '~/api/types'
import { i18n } from '~/i18n'
import { useLibraryStore } from './library'
import { useCourseStore } from './course'
import { reportError, toast } from './toasts'

const ACTIVE = new Set(['queued', 'running'])
export const isActive = (j: Job) => ACTIVE.has(j.status)

type ChangedListener = (e: { course: string; what: ChangedWhat; id?: string }) => void
const changedListeners = new Set<ChangedListener>()
type JobListener = (j: Job, prev: Job | undefined) => void
const jobListeners = new Set<JobListener>()

let source: EventSource | null = null

export function jobTarget(j: Job): RouteLocationRaw | null {
  const id = j.course
  const p = j.params ?? {}
  switch (j.type) {
    case 'course.plan':
      return { name: 'learn', params: { id } }
    case 'lesson.create': {
      const lid = p.lesson
        ? String(p.lesson)
        : j.result?.changed.map((c) => /^lessons\/([^/]+)\//.exec(c)?.[1]).find(Boolean)
      return lid ? { name: 'lesson', params: { id, lid } } : { name: 'learn', params: { id } }
    }
    case 'lesson.translate':
    case 'thread.answer':
      return p.lesson ? { name: 'lesson', params: { id, lid: String(p.lesson) } } : null
    case 'exam.grade':
      return p.attempt ? { name: 'attempt', params: { id, aid: String(p.attempt) } } : { name: 'practice', params: { id } }
    case 'bank.build':
    case 'bank.extend':
      return { name: 'practice', params: { id } }
    case 'reference.create':
      return { name: 'reference', params: { id } }
    case 'resources.find':
      return { name: 'sources', params: { id } }
  }
  return null
}

export const useJobsStore = defineStore('jobs', () => {
  const jobs = reactive<Record<string, Job>>({})
  const logs = reactive<Record<string, JobLogEntry[]>>({})
  const sse = reactive({ connected: false, everConnected: false })
  const drawerOpen = ref(false)
  const focusedJob = ref<string | null>(null)

  const jobList = computed(() =>
    Object.values(jobs).sort((a, b) => (a.created < b.created ? 1 : a.created > b.created ? -1 : 0)),
  )
  const activeJobs = computed(() => jobList.value.filter(isActive))

  function openDrawer(jid?: string) {
    drawerOpen.value = true
    if (jid) focusedJob.value = jid
  }

  function announce(j: Job) {
    const t = i18n.global.t
    if (j.status === 'cancelled') return
    const to = jobTarget(j)
    const color = useLibraryStore().courseColor(j.course)
    if (j.status === 'done') {
      toast({
        kind: 'ok',
        title: j.title,
        body: j.result?.summary,
        color,
        link: to ? { to, label: t('jobs.open') } : undefined,
      })
    } else if (j.status === 'failed') {
      toast({
        kind: 'error',
        title: t('jobs.failedTitle', { title: j.title }),
        body: j.error,
        color,
        link: { label: t('jobs.seeLog'), action: () => openDrawer(j.id) },
      })
    }
  }

  function upsert(job: Job) {
    const prev = jobs[job.id]
    const { log, ...rest } = job
    jobs[job.id] = { ...(prev ?? {}), ...rest } as Job
    if (log) logs[job.id] = log
    for (const l of jobListeners) l(jobs[job.id]!, prev)
    if (prev && isActive(prev) && !isActive(job)) announce(jobs[job.id]!)
  }

  function handle(ev: ServerEvent) {
    if (ev.type === 'job') {
      upsert(ev.job)
    } else if (ev.type === 'job.log') {
      const list = (logs[ev.id] ??= [])
      list.push(ev.entry)
      if (list.length > 500) list.splice(0, list.length - 500)
    } else if (ev.type === 'changed') {
      if (ev.course) useCourseStore().invalidate(ev.course)
      if (ev.what === 'course' || ev.what === 'syllabus' || ev.what === 'lesson' || ev.what === 'exam') {
        void useLibraryStore().loadCourses()
      }
      for (const l of changedListeners) l(ev)
    }
  }

  function connectEvents() {
    if (typeof window === 'undefined' || source) return
    source = new EventSource(EVENTS_URL)
    const onMsg = (m: MessageEvent) => {
      try {
        handle(JSON.parse(m.data) as ServerEvent)
      } catch {
        /* heartbeat or malformed line */
      }
    }
    source.onmessage = onMsg
    for (const name of ['job', 'job.log', 'changed']) source.addEventListener(name, onMsg as EventListener)
    source.onopen = () => {
      const wasDown = sse.everConnected && !sse.connected
      sse.connected = true
      sse.everConnected = true
      if (wasDown) void loadJobs()
    }
    source.onerror = () => {
      sse.connected = false
    }
  }

  async function loadJobs() {
    try {
      const list = await api.jobs()
      for (const j of list) {
        const prev = jobs[j.id]
        jobs[j.id] = { ...(prev ?? {}), ...j }
      }
    } catch {
      /* backend down; header displays state */
    }
  }

  async function loadLog(jid: string) {
    try {
      upsert(await api.job(jid))
    } catch {
      /* ignore */
    }
  }

  async function startJob(type: JobType, course: string, params: Record<string, unknown> = {}) {
    try {
      const j = await api.startJob({ type, course, params })
      upsert(j)
      return j
    } catch (e) {
      return reportError(e, i18n.global.t('jobs.startFailed'))
    }
  }

  async function resumeJob(jid: string, provider = '', model = '') {
    try {
      const j = await api.resumeJob(jid, { provider, model })
      upsert(j)
      return j
    } catch (e) {
      return reportError(e, i18n.global.t('jobs.startFailed'))
    }
  }

  async function cancelJob(jid: string) {
    try {
      upsert(await api.cancelJob(jid))
    } catch (e) {
      reportError(e)
    }
  }

  function trackJob(j: Job) {
    upsert(j)
  }

  function findActiveJob(
    type: JobType | string,
    courseId?: string,
    predicate: (j: Job) => boolean = () => true,
  ) {
    return jobList.value.find(
      (j) => j.type === type && (courseId === undefined || j.course === courseId) && isActive(j) && predicate(j),
    )
  }

  function reset() {
    for (const k of Object.keys(jobs)) delete jobs[k]
    for (const k of Object.keys(logs)) delete logs[k]
    focusedJob.value = null
  }

  return {
    jobs,
    logs,
    sse,
    drawerOpen,
    focusedJob,
    jobList,
    activeJobs,
    openDrawer,
    connectEvents,
    loadJobs,
    loadLog,
    startJob,
    resumeJob,
    cancelJob,
    trackJob,
    findActiveJob,
    reset,
  }
})

export const jobs = new Proxy({} as Record<string, Job>, {
  get(_, p) { return Reflect.get(useJobsStore().jobs, p) },
  set(_, p, v) { return Reflect.set(useJobsStore().jobs, p, v) },
  ownKeys() { return Reflect.ownKeys(useJobsStore().jobs) },
  getOwnPropertyDescriptor(_, p) { return Reflect.getOwnPropertyDescriptor(useJobsStore().jobs, p) },
})

export const logs = new Proxy({} as Record<string, JobLogEntry[]>, {
  get(_, p) { return Reflect.get(useJobsStore().logs, p) },
  set(_, p, v) { return Reflect.set(useJobsStore().logs, p, v) },
  ownKeys() { return Reflect.ownKeys(useJobsStore().logs) },
  getOwnPropertyDescriptor(_, p) { return Reflect.getOwnPropertyDescriptor(useJobsStore().logs, p) },
})

export const sse = {
  get connected() { return useJobsStore().sse.connected },
  set connected(v: boolean) { useJobsStore().sse.connected = v },
  get everConnected() { return useJobsStore().sse.everConnected },
  set everConnected(v: boolean) { useJobsStore().sse.everConnected = v },
}

export const drawerOpen = computed({
  get: () => useJobsStore().drawerOpen,
  set: (v: boolean) => { useJobsStore().drawerOpen = v },
})
export const focusedJob = computed({
  get: () => useJobsStore().focusedJob,
  set: (v: string | null) => { useJobsStore().focusedJob = v },
})
export const jobList = computed(() => useJobsStore().jobList)
export const activeJobs = computed(() => useJobsStore().activeJobs)

export const openDrawer = (jid?: string) => useJobsStore().openDrawer(jid)
export const connectEvents = () => useJobsStore().connectEvents()
export const loadJobs = () => useJobsStore().loadJobs()
export const loadLog = (jid: string) => useJobsStore().loadLog(jid)
export const startJob = (type: JobType, course: string, params: Record<string, unknown> = {}) =>
  useJobsStore().startJob(type, course, params)
export const resumeJob = (jid: string, provider = '', model = '') => useJobsStore().resumeJob(jid, provider, model)
export const cancelJob = (jid: string) => useJobsStore().cancelJob(jid)
export const trackJob = (j: Job) => useJobsStore().trackJob(j)
export const findActiveJob = (
  type: JobType | string,
  courseId?: string,
  predicate: (j: Job) => boolean = () => true,
) => useJobsStore().findActiveJob(type, courseId, predicate)

export function findJob(type: JobType, course: string, params: Record<string, unknown> = {}, activeOnly = true) {
  return computed(() =>
    useJobsStore().jobList.find(
      (j) =>
        j.type === type &&
        j.course === course &&
        (!activeOnly || isActive(j)) &&
        Object.entries(params).every(([k, v]) => j.params?.[k] === v),
    ),
  )
}

export function onChanged(fn: ChangedListener) {
  changedListeners.add(fn)
  if (getCurrentInstance()) onBeforeUnmount(() => changedListeners.delete(fn))
}
export function onJob(fn: JobListener) {
  jobListeners.add(fn)
  if (getCurrentInstance()) onBeforeUnmount(() => jobListeners.delete(fn))
}
