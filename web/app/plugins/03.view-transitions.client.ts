import { captureCourseMorph, playCourseMorph } from '~/composables/useCourseMorph'

/**
 * Strictly non-blocking FLIP morph plugin for course card <-> course header transitions.
 * Never returns a Promise from navigation guards, guaranteeing clicks always navigate
 * immediately across Firefox, Chromium, Safari, and WebKitGTK.
 */
export default defineNuxtPlugin(() => {
  if (typeof document === 'undefined') return
  const router = useRouter()

  router.beforeEach((to, from) => {
    const toCourse = to.params.id ? String(to.params.id) : null
    const fromCourse = from.params.id ? String(from.params.id) : null
    if (from.name === 'home' && toCourse && !to.meta.bare) {
      captureCourseMorph(toCourse, 'enter')
    } else if (to.name === 'home' && fromCourse && !from.meta.bare) {
      captureCourseMorph(fromCourse, 'exit')
    }
  })

  router.afterEach((to, from) => {
    const toCourse = to.params.id ? String(to.params.id) : null
    const fromCourse = from.params.id ? String(from.params.id) : null
    if (from.name === 'home' && toCourse && !to.meta.bare) {
      playCourseMorph(toCourse)
    } else if (to.name === 'home' && fromCourse && !from.meta.bare) {
      playCourseMorph(fromCourse)
    }
  })
})
