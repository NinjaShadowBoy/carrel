import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { createPinia, setActivePinia } from 'pinia'
import { defineComponent, h } from 'vue'
import { render } from '@testing-library/vue'
import { api } from '~/api/client'
import type { AppInfo, CourseDetail, Job } from '~/api/types'
import { onChanged, onJob, useJobsStore } from '~/stores/jobs'
import { useAppStore } from '~/stores/app'
import { useCourseStore } from '~/stores/course'
import { useLibraryStore } from '~/stores/library'
import { useUiStore } from '~/stores/ui'
import { useAiSetupStore } from '~/stores/aiSetup'

class FakeEventSource {
  static instances: FakeEventSource[] = []
  url: string
  closed = false
  onopen: ((ev: Event) => void) | null = null
  onmessage: ((ev: MessageEvent) => void) | null = null
  onerror: ((ev: Event) => void) | null = null
  private listeners = new Map<string, Set<EventListener>>()

  constructor(url: string) {
    this.url = url
    FakeEventSource.instances.push(this)
  }

  addEventListener(type: string, listener: EventListener) {
    let set = this.listeners.get(type)
    if (!set) {
      set = new Set()
      this.listeners.set(type, set)
    }
    set.add(listener)
  }

  removeEventListener(type: string, listener: EventListener) {
    this.listeners.get(type)?.delete(listener)
  }

  emitOpen() {
    this.onopen?.(new Event('open'))
  }

  emitMessage(data: unknown) {
    const ev = new MessageEvent('message', { data: typeof data === 'string' ? data : JSON.stringify(data) })
    this.onmessage?.(ev)
  }

  emitNamed(type: string, data: unknown = '') {
    const ev = new MessageEvent(type, { data: typeof data === 'string' ? data : JSON.stringify(data) })
    for (const l of this.listeners.get(type) ?? []) l(ev)
  }

  close() {
    this.closed = true
  }
}

function makeJob(overrides: Partial<Job> = {}): Job {
  return {
    id: 'job-1',
    type: 'lesson.create',
    course: 'GDGE',
    title: 'Write lesson 1',
    status: 'running',
    provider: 'claude',
    created: '2026-01-01T10:00:00Z',
    started: '2026-01-01T10:00:01Z',
    ...overrides,
  }
}

function makeAppInfo(): AppInfo {
  return {
    version: 'test',
    library: { name: 'Ensimag', path: '/ensimag' },
    recent_libraries: ['/ensimag'],
    settings: {
      ui_lang: 'en',
      theme: 'light',
      provider: 'claude',
      model: '',
      auto_grade: true,
      max_parallel_jobs: 2,
    },
    providers: [],
    plantuml: { java: false, jar: false },
  } as AppInfo
}

describe('Jobs store SSE & lifecycle reliability', () => {
  const originalEventSource = globalThis.EventSource

  beforeEach(() => {
    setActivePinia(createPinia())
    vi.restoreAllMocks()
    FakeEventSource.instances = []
    ;(globalThis as unknown as { EventSource: unknown }).EventSource = FakeEventSource
  })

  afterEach(() => {
    useJobsStore().disconnectEvents()
    vi.useRealTimers()
    ;(globalThis as unknown as { EventSource: unknown }).EventSource = originalEventSource
  })

  it('named ping SSE event resets watchdog timer and prevents spurious reconnects', () => {
    vi.useFakeTimers()
    const jobsStore = useJobsStore()

    jobsStore.connectEvents()
    expect(FakeEventSource.instances).toHaveLength(1)
    const first = FakeEventSource.instances[0]!
    first.emitOpen()
    expect(jobsStore.sse.connected).toBe(true)

    // Advance 35s, emit named `ping` heartbeat, then advance another 35s (70s total > 50s threshold)
    vi.advanceTimersByTime(35_000)
    first.emitNamed('ping', 'keepalive')
    vi.advanceTimersByTime(35_000)

    // Watchdog should NOT have closed or reconnected because `ping` refreshed lastEventAt
    expect(first.closed).toBe(false)
    expect(FakeEventSource.instances).toHaveLength(1)

    // Now go silent for > 50s (35s already elapsed since ping + 30s = 65s > 50s)
    vi.advanceTimersByTime(30_000)
    expect(jobsStore.sse.connected).toBe(false)
    expect(jobsStore.sse.reconnecting).toBe(true)
    vi.advanceTimersByTime(500)
    expect(FakeEventSource.instances).toHaveLength(2)
  })

  it('handles resync SSE event by clearing course cache, reloading state, and notifying changedListeners', async () => {
    const jobsStore = useJobsStore()
    const appStore = useAppStore()
    const courseStore = useCourseStore()
    const libStore = useLibraryStore()

    courseStore.setCourse({ id: 'GDGE', title: 'GDGE' } as CourseDetail)
    expect(courseStore.cached('GDGE')).not.toBeNull()

    const loadAppSpy = vi.spyOn(appStore, 'loadApp').mockImplementation(async () => {
      appStore.info = makeAppInfo()
      return appStore.info
    })
    const loadCoursesSpy = vi.spyOn(libStore, 'loadCourses').mockResolvedValue([])
    const jobsApiSpy = vi.spyOn(api, 'jobs').mockResolvedValue([])

    const changedEvents: Array<{ course?: string; what: string }> = []
    const offChanged = onChanged((e) => {
      changedEvents.push({ course: e.course, what: e.what })
    }, false)

    try {
      jobsStore.connectEvents()
      const es = FakeEventSource.instances[0]!
      es.emitOpen()

      // Send unnamed {"type":"resync"} message event
      es.emitMessage({ type: 'resync' })

      await vi.waitFor(() => {
        expect(loadAppSpy).toHaveBeenCalledTimes(1)
        expect(loadCoursesSpy).toHaveBeenCalledTimes(1)
        expect(jobsApiSpy).toHaveBeenCalledTimes(1)
        expect(changedEvents.length).toBeGreaterThan(0)
      })

      expect(courseStore.cached('GDGE')).toBeNull()
      expect(changedEvents.some((e) => e.course === 'GDGE' && e.what === 'course')).toBe(true)
      expect(changedEvents.some((e) => e.course === 'GDGE' && e.what === 'lesson')).toBe(true)

      // Also verify named `resync` SSE event triggers resync
      es.emitNamed('resync', '{}')
      await vi.waitFor(() => {
        expect(loadAppSpy).toHaveBeenCalledTimes(2)
      })
    } finally {
      offChanged()
    }
  })

  it('routes loadJobs() through upsert(), firing jobListeners and completion toasts', async () => {
    const jobsStore = useJobsStore()
    const uiStore = useUiStore()

    const running = makeJob({ id: 'j-42', status: 'running', title: 'Build exam bank' })
    jobsStore.trackJob(running)

    const seen: Array<{ status: string; prevStatus?: string }> = []
    const offJob = onJob((j, prev) => {
      seen.push({ status: j.status, prevStatus: prev?.status })
    }, false)

    try {
      const finished = makeJob({
        id: 'j-42',
        status: 'done',
        title: 'Build exam bank',
        finished: '2026-01-01T10:01:00Z',
        result: { summary: 'Created 12 questions', changed: [] },
      })
      vi.spyOn(api, 'jobs').mockResolvedValueOnce([finished])

      await jobsStore.loadJobs()

      expect(seen).toEqual([{ status: 'done', prevStatus: 'running' }])
      expect(jobsStore.jobs['j-42']?.status).toBe('done')
      expect(uiStore.toasts.some((t) => t.kind === 'ok' && t.title === 'Build exam bank')).toBe(true)
    } finally {
      offJob()
    }
  })

  it('keeps useAiSetupStore job listener active after first mounting component unmounts', async () => {
    const appStore = useAppStore()
    const jobsStore = useJobsStore()
    const loadAppSpy = vi.spyOn(appStore, 'loadApp').mockResolvedValue(makeAppInfo())

    let setupStore!: ReturnType<typeof useAiSetupStore>
    const Comp = defineComponent({
      setup() {
        setupStore = useAiSetupStore()
        return () => h('div')
      },
    })

    const { unmount } = render(Comp)
    const installJob = makeJob({ id: 'opencode-1', type: 'tools.opencode', course: '', status: 'running' })
    vi.spyOn(api, 'installOpenCode').mockResolvedValueOnce(installJob)

    await setupStore.installFree('opencode')
    // Unmount the component that first initialized useAiSetupStore
    unmount()

    // Now the install job finishes; listener must still fire loadApp(true)
    vi.spyOn(api, 'jobs').mockResolvedValueOnce([{ ...installJob, status: 'done' }])
    await jobsStore.loadJobs()

    expect(loadAppSpy).toHaveBeenCalledWith(true)
  })
})
