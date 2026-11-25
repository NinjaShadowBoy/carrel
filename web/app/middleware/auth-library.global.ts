import { useAppStore } from '~/stores/app'

const PC_ONLY = new Set([
  'library-picker',
  'welcome',
  'new-course',
  'settings',
  'analytics',
  'sources',
  'course-settings',
])

export function noLibraryRoute() {
  return useAppStore().info?.recent_libraries.length ? 'library-picker' : 'welcome'
}

export default defineNuxtRouteMiddleware(async (to) => {
  const appStore = useAppStore()
  if (!appStore.info && !appStore.loading && !appStore.unpaired) {
    await appStore.loadApp()
  }
  if (appStore.unpaired) {
    return to.name === 'pair'
      ? undefined
      : navigateTo({ name: 'pair', query: to.query.code ? { code: to.query.code } : {} })
  }
  if (appStore.onDevice) {
    if (PC_ONLY.has(String(to.name))) {
      return to.params.id
        ? navigateTo({ name: 'learn', params: { id: String(to.params.id) } })
        : navigateTo({ name: 'home' })
    }
    return undefined
  }
  if (
    appStore.info &&
    !appStore.info.library &&
    !['library-picker', 'welcome', 'settings', 'analytics'].includes(String(to.name))
  ) {
    return navigateTo({ name: noLibraryRoute() })
  }
  return undefined
})
