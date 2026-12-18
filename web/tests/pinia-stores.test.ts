import { describe, expect, it, vi, beforeEach, afterEach } from 'vitest'
import { createPinia, setActivePinia } from 'pinia'
import { defineComponent, h } from 'vue'
import { render } from '@testing-library/vue'
import { useAppStore } from '~/stores/app'
import { useLibraryStore } from '~/stores/library'
import { useCourseStore } from '~/stores/course'
import { useJobsStore } from '~/stores/jobs'
import { api, clearPrefetchCache, net, prefetchPath } from '~/api/client'
import { useNow } from '~/lib/now'
import type { AppInfo, CourseDetail, Job } from '~/api/types'

function mockAppInfo(overrides: Partial<AppInfo> = {}): AppInfo {
  return {
    version: 'test',
    library: { name: 'Studies', path: '/studies' },
    recent_libraries: ['/studies'],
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
    ...overrides,
  } as AppInfo
}

describe('Pinia stores reliability', () => {
  beforeEach(() => {
    setActivePinia(createPinia())
    vi.restoreAllMocks()
    net.offline = false
    net.browserOffline = false
    clearPrefetchCache()
  })

  afterEach(() => {
    vi.useRealTimers()
  })

  it('rolls back optimistic settings when saveSettings fails', async () => {
    const appStore = useAppStore()
    appStore.info = mockAppInfo()

    vi.spyOn(api, 'saveSettings').mockRejectedValueOnce(new Error('network error'))

    await expect(appStore.saveSettings({ theme: 'dark' })).rejects.toThrow('network error')
    expect(appStore.info?.settings.theme).toBe('light')
  })

  it('resets library and course caches when switching libraries', async () => {
    const appStore = useAppStore()
    const libStore = useLibraryStore()
    const courseStore = useCourseStore()

    appStore.info = mockAppInfo({ library: { name: 'Lib A', path: '/a' } })
    libStore.cards = [{ id: 'gdge', title: 'GDGE', short: 'GDGE', color: '#2563eb' } as never]
    courseStore.setCourse({ id: 'gdge', title: 'GDGE' } as CourseDetail)

    vi.spyOn(api, 'openLibrary').mockResolvedValueOnce(
      mockAppInfo({ library: { name: 'Lib B', path: '/b' } }),
    )

    await appStore.switchLibrary('/b')
    expect(appStore.info?.library?.path).toBe('/b')
    expect(libStore.cards).toHaveLength(0)
    expect(courseStore.cached('gdge')).toBeNull()
  })

  it('checks net.browserOffline in canStudy and compares library.path in setInfo', () => {
    const appStore = useAppStore()
    const libStore = useLibraryStore()
    appStore.info = mockAppInfo({ library: { name: 'Lib A', path: '/a' } })
    libStore.cards = [{ id: 'gdge', title: 'GDGE', short: 'GDGE', color: '#2563eb' } as never]

    expect(appStore.canStudy).toBe(true)
    net.browserOffline = true
    expect(appStore.canStudy).toBe(false)
    net.browserOffline = false
    expect(appStore.canStudy).toBe(true)

    // Same path in a new object must NOT clear caches
    appStore.setInfo(mockAppInfo({ library: { name: 'Lib A', path: '/a' } }))
    expect(libStore.cards).toHaveLength(1)

    // Different path MUST clear caches
    appStore.setInfo(mockAppInfo({ library: { name: 'Lib B', path: '/b' } }))
    expect(libStore.cards).toHaveLength(0)
  })

  it('clears net.offline on window online and discards stale in-flight prefetch after a mutation', async () => {
    net.offline = true
    net.browserOffline = true
    window.dispatchEvent(new Event('online'))
    expect(net.offline).toBe(false)
    expect(net.browserOffline).toBe(false)

    let resolvePrefetch!: (res: Response) => void
    const fetchSpy = vi.spyOn(globalThis, 'fetch')
      .mockImplementationOnce(
        () => new Promise<Response>((r) => { resolvePrefetch = r }),
      )
      .mockResolvedValueOnce(
        new Response(JSON.stringify(mockAppInfo()), { status: 200, headers: { 'Content-Type': 'application/json' } }),
      )
      .mockResolvedValueOnce(
        new Response(JSON.stringify({ id: 'fresh' }), { status: 200, headers: { 'Content-Type': 'application/json' } }),
      )

    // Start prefetch, then perform a mutation before prefetch resolves
    prefetchPath('courses/gdge')
    await api.saveSettings({ theme: 'dark' })

    // Now the pre-mutation prefetch finishes; it must NOT populate prefetchCache
    resolvePrefetch(new Response(JSON.stringify({ id: 'stale' }), { status: 200, headers: { 'Content-Type': 'application/json' } }))
    await Promise.resolve()
    await Promise.resolve()

    const detail = await api.course('gdge')
    expect((detail as unknown as { id: string }).id).toBe('fresh')
    expect(fetchSpy).toHaveBeenCalledTimes(3)
  })

  it('useNow runs 0 timers when idle and 1 shared timer only while jobs are active', async () => {
    vi.useFakeTimers()
    const jobsStore = useJobsStore()
    const setIntervalSpy = vi.spyOn(globalThis, 'setInterval')
    const clearIntervalSpy = vi.spyOn(globalThis, 'clearInterval')

    const Comp = defineComponent({
      setup() {
        const now = useNow(1000)
        return () => h('span', String(now.value))
      },
    })

    const a = render(Comp)
    const b = render(Comp)
    // Idle: 0 active jobs -> 0 timers
    expect(setIntervalSpy).not.toHaveBeenCalled()

    // Activate a job -> exactly 1 shared timer across both components
    const job: Job = {
      id: 'j1',
      type: 'lesson.create',
      course: 'GDGE',
      title: 'Lesson',
      status: 'running',
      provider: 'claude',
      created: '2026-01-01T00:00:00Z',
    }
    jobsStore.trackJob(job)
    await vi.waitFor(() => expect(setIntervalSpy).toHaveBeenCalledTimes(1))

    // Unmounting one consumer keeps the timer alive
    a.unmount()
    expect(clearIntervalSpy).not.toHaveBeenCalled()

    // Finishing the job stops the timer (back to 0 timers)
    jobsStore.trackJob({ ...job, status: 'done' })
    await vi.waitFor(() => expect(clearIntervalSpy).toHaveBeenCalledTimes(1))

    b.unmount()
  })
})
