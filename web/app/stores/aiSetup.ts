import { defineStore } from 'pinia'
import { computed, reactive } from 'vue'
import { api } from '~/api/client'
import type { ProviderTest } from '~/api/types'
import { useAppStore } from './app'
import { isActive, onJob, useJobsStore } from './jobs'
import { reportError } from './toasts'

export type FreeProvider = 'opencode' | 'kilo'

let offJobListener: (() => void) | null = null

export const useAiSetupStore = defineStore('aiSetup', () => {
  const installIds = reactive<Partial<Record<FreeProvider, string>>>({})
  const tests = reactive<Record<string, ProviderTest>>({})
  const testing = reactive<Record<string, boolean>>({})

  // Store-scoped listener: pass autoCleanup=false so unmounting the first
  // component that touches useAiSetupStore does not detach it.
  offJobListener?.()
  offJobListener = onJob((j, prev) => {
    if (Object.values(installIds).includes(j.id) && prev && isActive(prev) && !isActive(j)) {
      void useAppStore().loadApp(true)
    }
  }, false)

  const jobOf = (id: FreeProvider) => {
    const jid = installIds[id]
    return jid ? useJobsStore().jobs[jid] : undefined
  }

  const installingFor = (id: FreeProvider) => {
    const j = jobOf(id)
    return !!j && isActive(j)
  }

  const installStepFor = (id: FreeProvider) => {
    const jid = installIds[id]
    const l = jid ? useJobsStore().logs[jid] : undefined
    return l?.length ? l[l.length - 1]!.text : ''
  }

  const installErrorFor = (id: FreeProvider) => {
    const j = jobOf(id)
    return j?.status === 'failed' ? j.error ?? '' : ''
  }

  const installJob = computed(() => jobOf('opencode'))
  const installing = computed(() => installingFor('opencode'))
  const installStep = computed(() => installStepFor('opencode'))
  const installError = computed(() => installErrorFor('opencode'))

  const needsSetup = computed(() => {
    const info = useAppStore().info
    if (!info) return false
    return !info.providers.find((p) => p.id === info.settings.provider)?.available
  })

  async function installFree(id: FreeProvider) {
    try {
      const j = id === 'kilo' ? await api.installKilo() : await api.installOpenCode()
      installIds[id] = j.id
      useJobsStore().trackJob(j)
    } catch (e) {
      reportError(e)
    }
  }

  async function testProvider(id: string) {
    testing[id] = true
    try {
      tests[id] = await api.testProvider(id)
    } catch (e) {
      reportError(e)
    } finally {
      testing[id] = false
    }
  }

  async function signIn(id: string) {
    try {
      await api.signIn(id)
    } catch (e) {
      reportError(e)
    }
  }

  return {
    installIds,
    tests,
    testing,
    installingFor,
    installStepFor,
    installErrorFor,
    installJob,
    installing,
    installStep,
    installError,
    needsSetup,
    installFree,
    testProvider,
    signIn,
  }
})

export const installingFor = (id: FreeProvider) => useAiSetupStore().installingFor(id)
export const installStepFor = (id: FreeProvider) => useAiSetupStore().installStepFor(id)
export const installErrorFor = (id: FreeProvider) => useAiSetupStore().installErrorFor(id)
export const installJob = computed(() => useAiSetupStore().installJob)
export const installing = computed(() => useAiSetupStore().installing)
export const installStep = computed(() => useAiSetupStore().installStep)
export const installError = computed(() => useAiSetupStore().installError)
export const installFree = (id: FreeProvider) => useAiSetupStore().installFree(id)
export const installFreeModels = () => useAiSetupStore().installFree('opencode')
export const tests = new Proxy({} as Record<string, ProviderTest>, {
  get(_, p) { return Reflect.get(useAiSetupStore().tests, p) },
  set(_, p, v) { return Reflect.set(useAiSetupStore().tests, p, v) },
})
export const testing = new Proxy({} as Record<string, boolean>, {
  get(_, p) { return Reflect.get(useAiSetupStore().testing, p) },
  set(_, p, v) { return Reflect.set(useAiSetupStore().testing, p, v) },
})
export const testProvider = (id: string) => useAiSetupStore().testProvider(id)
export const signIn = (id: string) => useAiSetupStore().signIn(id)
export const needsSetup = computed(() => useAiSetupStore().needsSetup)
