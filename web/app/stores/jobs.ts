import { defineStore } from 'pinia'
import { computed, getCurrentInstance, onBeforeUnmount, reactive, ref } from 'vue'
import type { RouteLocationRaw } from 'vue-router'
import { api, clearEtags, clearPrefetchCache, EVENTS_URL } from '~/api/client'
import type { ChangedWhat, Job, JobLogEntry, JobType, ServerEvent } from '~/api/types'
import { i18n } from '~/i18n'
import { useAppStore } from './app'
import { useLibraryStore } from './library'
import { useCourseStore } from './course'
import { reportError, toast } from './toasts'

const ACTIVE = new Set(['queued', 'running'])
export const isActive = (j: Job) => ACTIVE.has(j.status)

type ChangedListener = (e: { course?: string; what: ChangedWhat; id?: string }) => void
const changedListeners = new Set<ChangedListener>()
type JobListener = (j: Job, prev: Job | undefined) => void
const jobListeners = new Set<JobListener>()

let source: EventSource | null = null
let reconnectTimer: ReturnType<typeof setTimeout> | null = null
let watchdogTimer: ReturnType<typeof setInterval> | null = null
let lastEventAt = 0
let reconnectAttempt = 0
let listenersBound = false
let boundOnline: (() => void) | null = null
let boundOffline: (() => void) | null = null
let boundVisibility: (() => void) | null = null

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
  const sse = reactive({ connected: false, everConnected: false, reconnecting: false })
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
    lastEventAt = Date.now()
    if (ev.type === 'job') {
      upsert(ev.job)
    } else if (ev.type === 'job.log') {
      const list = (logs[ev.id] ??= [])
      list.push(ev.entry)
      if (list.length > 500) list.splice(0, list.length - 500)
    } else if (ev.type === 'changed') {
      clearPrefetchCache()
      if (ev.what === 'library') {
        clearEtags()
        useLibraryStore().reset()
        useCourseStore().clearCache()
        reset()
        void useAppStore().loadApp().then(() => {
          void useLibraryStore().loadCourses()
          void loadJobs()
        })
      } else if (ev.what === 'settings') {
        void useAppStore().loadApp()
      } else if (ev.what === 'jobs') {
        void loadJobs()
      } else {
        if (ev.course) useCourseStore().invalidate(ev.course)
        if (ev.what === 'course' || ev.what === 'syllabus' || ev.what === 'lesson' || ev.what === 'exam') {
          void useLibraryStore().loadCourses()
        }
      }
      for (const l of changedListeners) l(ev)
    } else if (ev.type === 'resync') {
      void resyncAfterReconnect()
    }
  }

  async function resyncAfterReconnect() {
    const courseStore = useCourseStore()
    const openCourseIds = Object.keys(courseStore.byId)
    clearEtags()
    clearPrefetchCache()
    courseStore.clearCache()
    await useAppStore().loadApp()
    if (useAppStore().info?.library) {
      await Promise.allSettled([useLibraryStore().loadCourses(), loadJobs()])
    } else {
      await loadJobs()
    }
    if (openCourseIds.length > 0) {
      for (const cid of openCourseIds) {
        for (const what of ['course', 'lesson', 'exam', 'glossary', 'materials'] as const) {
          for (const l of changedListeners) l({ course: cid, what })
        }
      }
    } else {
      for (const l of changedListeners) l({ what: 'course' })
    }
  }

  function closeSource() {
    if (source) {
      try {
        source.close()
      } catch {
        /* ignore */
      }
      source = null
    }
  }

  function scheduleReconnect(immediate = false) {
    if (typeof window === 'undefined') return
    if (reconnectTimer) clearTimeout(reconnectTimer)
    sse.connected = false
    sse.reconnecting = true
    const base = immediate ? 150 : Math.min(30_000, 1000 * Math.pow(2, Math.min(reconnectAttempt, 5)))
    const jitter = immediate ? 0 : Math.floor(Math.random() * 400)
    reconnectAttempt++
    reconnectTimer = setTimeout(() => {
      reconnectTimer = null
      openSource()
    }, base + jitter)
  }

  function openSource() {
    if (typeof window === 'undefined') return
    closeSource()
    const es = new EventSource(EVENTS_URL)
    source = es
    lastEventAt = Date.now()
    const onMsg = (m: MessageEvent) => {
      lastEventAt = Date.now()
      try {
        handle(JSON.parse(m.data) as ServerEvent)
      } catch {
        /* heartbeat or malformed line */
      }
    }
    es.onmessage = onMsg
    for (const name of ['job', 'job.log', 'changed']) es.addEventListener(name, onMsg as EventListener)
    es.addEventListener('ping', () => {
      lastEventAt = Date.now()
    })
    es.addEventListener('resync', () => {
      lastEventAt = Date.now()
      void resyncAfterReconnect()
    })
    es.onopen = () => {
      const wasDown = sse.everConnected && !sse.connected
      sse.connected = true
      sse.everConnected = true
      sse.reconnecting = false
      reconnectAttempt = 0
      lastEventAt = Date.now()
      if (wasDown) void resyncAfterReconnect()
    }
    es.onerror = () => {
      if (source !== es) return
      closeSource()
      scheduleReconnect(false)
    }
  }

  function connectEvents() {
    if (typeof window === 'undefined') return
    if (!listenersBound) {
      listenersBound = true
      boundOnline = () => {
        if (!sse.connected) scheduleReconnect(true)
      }
      boundOffline = () => {
        sse.connected = false
      }
      boundVisibility = () => {
        if (document.visibilityState === 'visible') {
          if (!sse.connected || Date.now() - lastEventAt > 45_000) {
            scheduleReconnect(true)
          }
        }
      }
      window.addEventListener('online', boundOnline)
      window.addEventListener('offline', boundOffline)
      document.addEventListener('visibilitychange', boundVisibility)
      watchdogTimer = setInterval(() => {
        // Backend sends SSE heartbeats every 20s; reconnect after 50s of silence (e.g. laptop sleep).
        if (sse.connected && Date.now() - lastEventAt > 50_000) {
          scheduleReconnect(true)
        }
      }, 15_000)
    }
    if (!source && !reconnectTimer) openSource()
  }

  function disconnectEvents() {
    closeSource()
    if (reconnectTimer) {
      clearTimeout(reconnectTimer)
      reconnectTimer = null
    }
    if (watchdogTimer) {
      clearInterval(watchdogTimer)
      watchdogTimer = null
    }
    if (listenersBound && typeof window !== 'undefined') {
      if (boundOnline) window.removeEventListener('online', boundOnline)
      if (boundOffline) window.removeEventListener('offline', boundOffline)
      if (boundVisibility) document.removeEventListener('visibilitychange', boundVisibility)
      boundOnline = null
      boundOffline = null
      boundVisibility = null
      listenersBound = false
    }
    reconnectAttempt = 0
    lastEventAt = 0
    sse.connected = false
    sse.everConnected = false
    sse.reconnecting = false
  }

  async function loadJobs() {
    try {
      const list = await api.jobs()
      const seen = new Set<string>()
      for (const j of list) {
        seen.add(j.id)
        upsert(j)
      }
      for (const id of Object.keys(jobs)) {
        if (!seen.has(id)) {
          delete jobs[id]
          delete logs[id]
        }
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

  function removeLocalJob(jid: string): { job: Job; log?: JobLogEntry[] } | null {
    const prev = jobs[jid]
    if (!prev) return null
    const prevLog = logs[jid]
    delete jobs[jid]
    delete logs[jid]
    return { job: prev, log: prevLog }
  }

  function restoreLocalJob(snapshot: { job: Job; log?: JobLogEntry[] } | null) {
    if (!snapshot) return
    jobs[snapshot.job.id] = snapshot.job
    if (snapshot.log) logs[snapshot.job.id] = snapshot.log
  }

  async function clearFinished() {
    const removed: { job: Job; log?: JobLogEntry[] }[] = []
    for (const j of Object.values(jobs)) {
      if (!isActive(j)) {
        const snap = removeLocalJob(j.id)
        if (snap) removed.push(snap)
      }
    }
    try {
      await api.clearFinishedJobs()
    } catch (e) {
      for (const snap of removed) restoreLocalJob(snap)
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
    disconnectEvents,
    loadJobs,
    loadLog,
    startJob,
    resumeJob,
    cancelJob,
    removeLocalJob,
    restoreLocalJob,
    clearFinished,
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
  get reconnecting() { return useJobsStore().sse.reconnecting },
  set reconnecting(v: boolean) { useJobsStore().sse.reconnecting = v },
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

export function onChanged(fn: ChangedListener, autoCleanup = true) {
  changedListeners.add(fn)
  const off = () => {
    changedListeners.delete(fn)
  }
  if (autoCleanup && getCurrentInstance()) onBeforeUnmount(off)
  return off
}
export function onJob(fn: JobListener, autoCleanup = true) {
  jobListeners.add(fn)
  const off = () => {
    jobListeners.delete(fn)
  }
  if (autoCleanup && getCurrentInstance()) onBeforeUnmount(off)
  return off
}
