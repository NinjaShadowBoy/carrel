import { onBeforeUnmount, onMounted, ref } from 'vue'
import type { Lang, TextQuoteAnchor } from '../api/types'
import { anchorFromRange } from '../lib/anchor'

export function useTextSelection(roots: Map<Lang, HTMLElement>) {
  const sel = ref<{ anchor: TextQuoteAnchor; lang: Lang; rect: DOMRect; range: Range } | null>(null)
  let timer = 0
  function readSelection() {
    if (document.activeElement?.closest('.seltool')) return
    const selection = window.getSelection()
    if (!selection || selection.rangeCount === 0 || selection.isCollapsed) { sel.value = null; return }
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
    sel.value = null
  }
  const onSelectionChange = () => { clearTimeout(timer); timer = window.setTimeout(readSelection, 180) }
  const onScroll = () => {
    if (sel.value) sel.value = { ...sel.value, rect: sel.value.range.getBoundingClientRect() }
  }
  onMounted(() => { document.addEventListener('selectionchange', onSelectionChange); window.addEventListener('scroll', onScroll, { passive: true }) })
  onBeforeUnmount(() => {
    document.removeEventListener('selectionchange', onSelectionChange)
    window.removeEventListener('scroll', onScroll)
    clearTimeout(timer)
  })
  return { sel }
}
