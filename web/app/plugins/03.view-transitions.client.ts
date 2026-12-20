import { nextTick } from 'vue'
import { clearMorphCourse, setMorphCourse } from '~/composables/useCourseMorph'

export default defineNuxtPlugin(() => {
  const router = useRouter()
  if (typeof document === 'undefined') return

  let navDone: (() => void) | null = null
  router.afterEach(() => {
    if (navDone) {
      const done = navDone
      navDone = null
      done()
    }
  })

  router.beforeResolve(async (to, from) => {
    if (typeof document.startViewTransition !== 'function') return
    if (window.matchMedia('(prefers-reduced-motion: reduce)').matches) return

    const toCourse = to.params.id ? String(to.params.id) : null
    const fromCourse = from.params.id ? String(from.params.id) : null
    const enteringCourse = from.name === 'home' && !!toCourse && !to.meta.bare
    const exitingCourse = to.name === 'home' && !!fromCourse && !from.meta.bare
    if (!enteringCourse && !exitingCourse) return

    const cid = enteringCourse ? toCourse! : fromCourse!
    // Apply unique view-transition-name values before the browser captures the old snapshot.
    setMorphCourse(cid)
    await nextTick()

    await new Promise<void>((releaseNav) => {
      let finishedCalled = false
      const cleanup = () => {
        if (finishedCalled) return
        finishedCalled = true
        clearMorphCourse(cid)
      }

      try {
        const vt = document.startViewTransition(async () => {
          const rendered = new Promise<void>((resolveRendered) => {
            const timer = setTimeout(resolveRendered, 260)
            navDone = () => {
              clearTimeout(timer)
              resolveRendered()
            }
          })
          releaseNav()
          await rendered
          await nextTick()
          await new Promise<void>((r) => requestAnimationFrame(() => r()))
        })
        vt.finished.then(cleanup, cleanup)
      } catch {
        releaseNav()
        cleanup()
      }
    })
  })
})
