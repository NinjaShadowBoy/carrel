import { onBeforeUnmount, onMounted, ref, watch } from 'vue'
import type { Lang, TextQuoteAnchor } from '../api/types'
import { anchorFromRange } from '../lib/anchor'

/** Name of the CSS highlight on the passage being asked about (prose.css). */
const ASKED = 'carrel-asked'

export function useTextSelection(roots: Map<Lang, HTMLElement>) {
  const sel = ref<{ anchor: TextQuoteAnchor; lang: Lang; rect: DOMRect; range: Range } | null>(null)
  /** The question being typed about the selection. A click elsewhere does not throw it away. */
  const draft = ref('')
  let timer = 0
  function drop() {
    if (!draft.value.trim()) sel.value = null
  }
  function readSelection() {
    if (document.activeElement?.closest('.seltool')) return
    const selection = window.getSelection()
    if (!selection || selection.rangeCount === 0 || selection.isCollapsed) { drop(); return }
    const range = selection.getRangeAt(0)
    for (const [lang, root] of roots) {
      if (!root.contains(range.commonAncestorContainer)) continue
      const node = range.commonAncestorContainer
      if ((node as Element).closest?.('.no-anchor') || node.parentElement?.closest('.no-anchor')) break
      const anchor = anchorFromRange(root, range)
      if (anchor && anchor.quote.length >= 2) {
        sel.value = { anchor, lang, rect: range.getBoundingClientRect(), range: range.cloneRange() }
        return
      }
    }
    drop()
  }
  const onSelectionChange = () => { clearTimeout(timer); timer = window.setTimeout(readSelection, 180) }
  const onScroll = () => {
    if (sel.value) sel.value = { ...sel.value, rect: sel.value.range.getBoundingClientRect() }
  }
  // Focusing the question field takes the browser's own selection colour away.
  watch(() => sel.value?.range, (range) => {
    if (typeof CSS === 'undefined' || !CSS.highlights || typeof Highlight === 'undefined') return
    if (range) CSS.highlights.set(ASKED, new Highlight(range))
    else CSS.highlights.delete(ASKED)
  })
  watch(sel, (now) => { if (!now) draft.value = '' })
  onMounted(() => { document.addEventListener('selectionchange', onSelectionChange); window.addEventListener('scroll', onScroll, { passive: true }) })
  onBeforeUnmount(() => {
    document.removeEventListener('selectionchange', onSelectionChange)
    window.removeEventListener('scroll', onScroll)
    clearTimeout(timer)
    sel.value = null
    if (typeof CSS !== 'undefined') CSS.highlights?.delete(ASKED)
  })
  return { sel, draft }
}
