import { onBeforeUnmount, onMounted, ref } from 'vue'

export function useReadingProgress() {
  // Subtle reading progress rail pinned beneath the sticky header
  const readProgress = ref(0)
  let rafProgress = 0
  function updateReadProgress() {
    rafProgress = 0
    const doc = document.documentElement
    const max = doc.scrollHeight - window.innerHeight
    readProgress.value = max > 120 ? Math.max(0, Math.min(1, window.scrollY / max)) : 0
  }
  function onScrollProgress() {
    if (!rafProgress) rafProgress = requestAnimationFrame(updateReadProgress)
  }
  onMounted(() => {
    updateReadProgress()
    window.addEventListener('scroll', onScrollProgress, { passive: true })
    window.addEventListener('resize', onScrollProgress, { passive: true })
  })
  onBeforeUnmount(() => {
    if (rafProgress) cancelAnimationFrame(rafProgress)
    window.removeEventListener('scroll', onScrollProgress)
    window.removeEventListener('resize', onScrollProgress)
  })
  return readProgress
}
