import { describe, expect, it, vi, beforeEach } from 'vitest'
import { createPinia, setActivePinia } from 'pinia'
import { useAppStore } from '~/stores/app'
import { useLibraryStore } from '~/stores/library'
import { useCourseStore } from '~/stores/course'
import { api } from '~/api/client'
import type { AppInfo, CourseDetail } from '~/api/types'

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
})
