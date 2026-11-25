import { computed, nextTick, onBeforeUnmount, onMounted, reactive, ref, watch, type Ref } from 'vue'
import type { Lang, Thread } from '../api/types'
import { clearAnchors, ensureThreadSlot, highlightAnchor } from '../lib/anchor'

const CARD_GAP = 8

function compareDomOrder(a: HTMLElement | undefined, b: HTMLElement | undefined): number {
  if (!a || !b || a === b) return 0
  const pos = a.compareDocumentPosition(b)
  if (pos & Node.DOCUMENT_POSITION_FOLLOWING) return -1
  if (pos & Node.DOCUMENT_POSITION_PRECEDING) return 1
  return 0
}

export function useLessonAnchors(options: {
  roots: Map<Lang, HTMLElement>
  threads: Ref<Thread[]>
  useMargin: Ref<boolean>
  bodyEl: Ref<HTMLElement | null>
  marginEl: Ref<HTMLElement | null>
}) {
  const { roots } = options
  const marks = new Map<string, HTMLElement>()
  const slots = new Map<string, HTMLElement>()
  const tick = ref(0)
  const activeThread = ref<string | null>(null)
  const tops = reactive<Record<string, number>>({})
  const marginHeight = ref(0)
  const anchored = computed(() => { void tick.value; return options.threads.value.filter((th) => marks.has(th.id)) })
  const unanchored = computed(() => { void tick.value; return options.threads.value.filter((th) => !marks.has(th.id)) })
  const inlineThreads = computed(() => {
    void tick.value
    if (options.useMargin.value) return []
    return anchored.value
      .filter((th) => slots.get(th.id)?.isConnected)
      .sort((a, b) => compareDomOrder(marks.get(a.id), marks.get(b.id)))
  })
  let ro: ResizeObserver | null = null
  let raf = 0
  function layout() {
    if (!options.useMargin.value || !options.bodyEl.value) return
    const base = (options.marginEl.value ?? options.bodyEl.value).getBoundingClientRect().top
    const topOf = (mark: HTMLElement | undefined) => ((mark?.closest('details.lsec:not([open])')?.querySelector('summary') ?? mark)?.getBoundingClientRect().top ?? 0)
    const items = anchored.value
      .map((th) => {
        const card = options.marginEl.value?.querySelector<HTMLElement>(`[data-thread-card="${CSS.escape(th.id)}"]`)
        return {
          th,
          ideal: Math.max(0, topOf(marks.get(th.id)) - base - 4),
          h: card?.offsetHeight ?? 44,
        }
      })
      .sort((a, b) => a.ideal - b.ideal || compareDomOrder(marks.get(a.th.id), marks.get(b.th.id)))

    if (!items.length) {
      marginHeight.value = 0
      return
    }

    const pos = new Array<number>(items.length)
    const activeIdx = activeThread.value ? items.findIndex((it) => it.th.id === activeThread.value) : -1
    if (activeIdx >= 0) {
      // Pin the active thread beside its highlight; nudge colliding siblings up/down.
      pos[activeIdx] = items[activeIdx].ideal
      for (let i = activeIdx - 1; i >= 0; i--) {
        pos[i] = Math.min(items[i].ideal, pos[i + 1] - items[i].h - CARD_GAP)
      }
      if (pos[0] < 0) {
        let floor = 0
        for (let i = 0; i <= activeIdx; i++) {
          pos[i] = Math.max(pos[i], floor)
          floor = pos[i] + items[i].h + CARD_GAP
        }
      }
      for (let i = activeIdx + 1; i < items.length; i++) {
        pos[i] = Math.max(items[i].ideal, pos[i - 1] + items[i - 1].h + CARD_GAP)
      }
    } else {
      let floor = 0
      for (let i = 0; i < items.length; i++) {
        pos[i] = Math.max(items[i].ideal, floor)
        floor = pos[i] + items[i].h + CARD_GAP
      }
    }

    for (let i = 0; i < items.length; i++) tops[items[i].th.id] = Math.round(pos[i])
    const last = items.length - 1
    marginHeight.value = Math.round(pos[last] + items[last].h + CARD_GAP)
  }
  const schedule = () => { cancelAnimationFrame(raf); raf = requestAnimationFrame(layout) }
  function markActive() {
    for (const root of roots.values()) root.querySelectorAll<HTMLElement>('mark.anchor').forEach((m) => m.classList.toggle('active', m.dataset.thread === activeThread.value))
  }
  watch(activeThread, () => {
    markActive()
    schedule()
  })
  function applyAnchors(lang: Lang) {
    const root = roots.get(lang)
    if (!root?.isConnected) return
    root.querySelectorAll('.thread-slot').forEach((s) => s.remove())
    clearAnchors(root)
    for (const [tid, mark] of marks) if (!mark.isConnected || root.contains(mark)) marks.delete(tid)
    for (const th of options.threads.value) {
      if (!th.anchor || th.lang !== lang) continue
      const mark = highlightAnchor(root, th.anchor, th.id, th.status === 'pending' ? 'pending' : '')
      if (!mark) continue
      marks.set(th.id, mark)
      const all = root.querySelectorAll<HTMLElement>(`mark.anchor[data-thread="${CSS.escape(th.id)}"]`)
      for (const m of all) {
        m.setAttribute('tabindex', '0')
        m.setAttribute('role', 'button')
      }
      const endMark = all.length ? all[all.length - 1] : mark
      const slot = ensureThreadSlot(root, endMark)
      if (slot) slots.set(th.id, slot)
    }
    markActive(); tick.value++
    void nextTick(() => {
      observeTargets()
      requestAnimationFrame(layout)
    })
  }
  function applyAll() { marks.clear(); slots.clear(); for (const lang of roots.keys()) applyAnchors(lang); tick.value++ }
  function observeTargets() {
    ro?.disconnect()
    if (options.bodyEl.value) ro?.observe(options.bodyEl.value)
    options.marginEl.value?.querySelectorAll<HTMLElement>('[data-thread-card]').forEach((card) => ro?.observe(card))
  }
  watch(() => options.threads.value.map((th) => `${th.id}:${th.status}:${th.lang}`).join('|'), () => nextTick(applyAll))
  watch([options.useMargin, anchored], () => nextTick(() => { observeTargets(); schedule() }))
  watch([options.bodyEl, options.marginEl], observeTargets)
  onMounted(() => { ro = new ResizeObserver(schedule); observeTargets(); window.addEventListener('resize', schedule) })
  onBeforeUnmount(() => { window.removeEventListener('resize', schedule); ro?.disconnect(); cancelAnimationFrame(raf) })
  return { roots, marks, slots, activeThread, tops, marginHeight, anchored, unanchored, inlineThreads, layout, schedule, applyAnchors, applyAll, markActive }
}
