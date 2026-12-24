import { beforeEach, describe, expect, it, vi } from 'vitest'
import { createPinia, setActivePinia } from 'pinia'
import { api } from '~/api/client'
import type { AppInfo } from '~/api/types'
import { useAppStore } from '~/stores/app'

type Guard = (to: { name: string; query: object; params: object }) => Promise<unknown>

const home = { name: 'home', query: {}, params: {} }

function firstRunInfo(patch: Partial<AppInfo> = {}): AppInfo {
  return {
    version: '0',
    library: null,
    recent_libraries: [],
    settings: { ui_lang: 'en', theme: 'system' },
    providers: [],
    ...patch,
  } as unknown as AppInfo
}

/** A request the test answers by hand. */
function pending<T>() {
  let resolve!: (value: T) => void
  const promise = new Promise<T>((done) => (resolve = done))
  return { promise, resolve }
}

async function loadGuard() {
  vi.stubGlobal('defineNuxtRouteMiddleware', (guard: Guard) => guard)
  vi.stubGlobal('navigateTo', (to: unknown) => to)
  return import('~/middleware/auth-library.global')
}

describe('First run', () => {
  beforeEach(() => {
    setActivePinia(createPinia())
    vi.restoreAllMocks()
  })

  it('opens onboarding when a settings event reloads the app during boot', async () => {
    const { default: guard } = await loadGuard()
    const boot = pending<AppInfo>()
    const reload = pending<AppInfo>()
    vi.spyOn(api, 'app').mockReturnValueOnce(boot.promise).mockReturnValueOnce(reload.promise)

    const navigation = (guard as unknown as Guard)(home)
    // The backend finished probing the AI tools: the event reloads the app info.
    void useAppStore().loadApp()
    boot.resolve(firstRunInfo())
    // The first answer is fully processed while the second is still on its way.
    await new Promise((done) => setTimeout(done, 0))
    reload.resolve(firstRunInfo())

    expect(await navigation).toEqual({ name: 'welcome' })
  })

  it('waits for a load that started before the first navigation', async () => {
    const { default: guard } = await loadGuard()
    const early = pending<AppInfo>()
    const request = vi.spyOn(api, 'app').mockReturnValue(early.promise)

    void useAppStore().loadApp()
    const navigation = (guard as unknown as Guard)(home)
    early.resolve(firstRunInfo())

    expect(await navigation).toEqual({ name: 'welcome' })
    expect(request).toHaveBeenCalledTimes(1)
  })

  it('names the onboarding route once a failed first load recovers', async () => {
    const { default: guard, libraryGate } = await loadGuard()
    vi.spyOn(console, 'error').mockImplementation(() => {})
    vi.spyOn(api, 'app').mockRejectedValueOnce(new Error('not ready')).mockResolvedValueOnce(firstRunInfo())

    expect(await (guard as unknown as Guard)(home)).toBeUndefined()
    expect(libraryGate('home')).toBeNull()
    await useAppStore().loadApp()

    expect(libraryGate('home')).toBe('welcome')
    expect(libraryGate('welcome')).toBeNull()
  })

  it('leaves the home page alone once a library is open', async () => {
    const { default: guard, libraryGate } = await loadGuard()
    vi.spyOn(api, 'app').mockResolvedValue(firstRunInfo({ library: { path: '/l', name: 'l' } }))

    expect(await (guard as unknown as Guard)(home)).toBeUndefined()
    expect(libraryGate('home')).toBeNull()
  })
})
