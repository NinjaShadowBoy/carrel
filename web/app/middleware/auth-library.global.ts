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

const NO_LIBRARY_NEEDED = new Set(['library-picker', 'welcome', 'settings', 'analytics'])

/**
 * Where to go when `routeName` needs a library and none is open: onboarding on
 * a first run, else the library picker. Null when the route is fine, or while
 * the app info is still unknown.
 */
export function libraryGate(routeName: string): string | null {
  const { info, onDevice } = useAppStore()
  if (!info || onDevice || info.library || NO_LIBRARY_NEEDED.has(routeName)) return null
  return info.recent_libraries.length ? 'library-picker' : 'welcome'
}

export default defineNuxtRouteMiddleware(async (to) => {
  const appStore = useAppStore()
  if (!appStore.unpaired) await appStore.ensureApp()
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
  const gate = libraryGate(String(to.name))
  return gate ? navigateTo({ name: gate }) : undefined
})
