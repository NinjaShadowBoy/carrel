import { computed, nextTick, onBeforeUnmount, onMounted, reactive, ref, watch, type Ref } from 'vue'
import type { TocEntry } from '../lib/markdown'

export function useLessonSections<L extends string>(roots: Map<L, HTMLElement>, key: Ref<string>, schedule: () => void) {
  const toc = ref<TocEntry[]>([])
  const activeSec = ref(-1)
  const folded = reactive(new Set<number>())
  const listening = new WeakSet<HTMLElement>()
  watch(key, () => {
    folded.clear()
    try { for (const n of JSON.parse(localStorage.getItem(key.value) ?? '[]') as number[]) folded.add(n) }
    catch { /* storage unavailable: everything open */ }
  }, { immediate: true })
  function saveFolded() {
    try {
      if (folded.size) localStorage.setItem(key.value, JSON.stringify([...folded]))
      else localStorage.removeItem(key.value)
    } catch { /* ignore */ }
  }
  function syncDetails(root: HTMLElement) {
    root.querySelectorAll<HTMLDetailsElement>('details.lsec').forEach((el) => {
      const open = !folded.has(Number(el.dataset.sec))
      if (el.open !== open) el.open = open
    })
  }
  function syncAll() { for (const root of roots.values()) syncDetails(root); schedule() }
  function onToggle(ev: Event) {
    const el = ev.target as HTMLDetailsElement
    if (!el.classList?.contains('lsec')) return
    const n = Number(el.dataset.sec)
    if (el.open === !folded.has(n)) return
    if (el.open) folded.delete(n); else folded.add(n)
    saveFolded(); syncAll()
  }
  const allFolded = computed(() => toc.value.length > 0 && toc.value.every((entry) => folded.has(entry.index)))
  function foldAll(fold: boolean) {
    folded.clear()
    if (fold) for (const entry of toc.value) folded.add(entry.index)
    saveFolded(); syncAll()
  }
  function goTo(entry: TocEntry) {
    if (folded.delete(entry.index)) { saveFolded(); syncAll() }
    void nextTick(() => document.getElementById(entry.id)?.closest('summary')?.scrollIntoView({ behavior: 'smooth', block: 'start' }))
  }
  function spy() {
    let cur = -1
    for (const entry of toc.value) {
      const el = document.getElementById(entry.id)
      if (el && el.getBoundingClientRect().top < 140) cur = entry.index
    }
    activeSec.value = cur
  }
  let spyRaf = 0
  const onScroll = () => { cancelAnimationFrame(spyRaf); spyRaf = requestAnimationFrame(spy) }
  onMounted(() => window.addEventListener('scroll', onScroll, { passive: true }))
  onBeforeUnmount(() => { window.removeEventListener('scroll', onScroll); cancelAnimationFrame(spyRaf) })
  function onFoldClick(ev: MouseEvent) {
    const btn = (ev.target as HTMLElement).closest?.<HTMLButtonElement>('[data-fold-sec]')
    if (!btn) return
    const details = btn.closest<HTMLDetailsElement>('details.lsec')
    if (!details) return
    const n = Number(details.dataset.sec)
    if (!Number.isFinite(n)) return
    const summary = details.querySelector<HTMLElement>(':scope > summary')
    folded.add(n)
    saveFolded()
    syncAll()
    if (summary) {
      const headerH = parseFloat(getComputedStyle(document.documentElement).getPropertyValue('--header-h')) || 52
      const top = summary.getBoundingClientRect().top
      if (top < headerH + 12) {
        window.scrollTo({ top: Math.max(0, window.scrollY + top - headerH - 12), behavior: 'auto' })
      }
      summary.focus({ preventScroll: true })
    }
    spy()
  }
  function listen(root: HTMLElement) {
    if (listening.has(root)) return
    root.addEventListener('toggle', onToggle, true)
    root.addEventListener('click', onFoldClick)
    listening.add(root)
  }
  return { toc, activeSec, folded, allFolded, syncDetails, syncAll, onToggle, foldAll, goTo, spy, listen }
}
