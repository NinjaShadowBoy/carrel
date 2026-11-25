// Text-quote anchors ({quote, prefix, suffix}) over rendered lesson text.
//
// The text model is the concatenation of the visible text nodes of a root
// element with whitespace runs collapsed to one space. Selections are turned
// into anchors against this model and anchors are found again by searching it,
// so both directions agree even if the markdown is re-rendered.
import type { TextQuoteAnchor } from '../api/types'

const SKIP = '.katex-mathml, [data-carrel-block], .thread-slot, .no-anchor, script, style, button'
const CONTEXT = 32

interface TextModel {
  text: string
  nodes: Text[] // per character
  offsets: number[] // per character
}

function buildModel(root: Element): TextModel {
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT, {
    acceptNode(n) {
      const p = n.parentElement
      if (!p || p.closest(SKIP)) return NodeFilter.FILTER_REJECT
      return NodeFilter.FILTER_ACCEPT
    },
  })
  let text = ''
  const nodes: Text[] = []
  const offsets: number[] = []
  let prevSpace = true
  for (let n = walker.nextNode() as Text | null; n; n = walker.nextNode() as Text | null) {
    const s = n.data
    for (let i = 0; i < s.length; i++) {
      const ws = /\s/.test(s[i])
      if (ws && prevSpace) continue
      text += ws ? ' ' : s[i]
      nodes.push(n)
      offsets.push(i)
      prevSpace = ws
    }
  }
  return { text, nodes, offsets }
}

const norm = (s: string) => s.replace(/\s+/g, ' ')

/** Anchor for the current selection inside root, or null if it is empty or outside. */
export function anchorFromRange(root: Element, range: Range): TextQuoteAnchor | null {
  if (range.collapsed || !root.contains(range.commonAncestorContainer)) return null
  const m = buildModel(root)
  let s = -1
  let e = -1
  for (let i = 0; i < m.text.length; i++) {
    const node = m.nodes[i]
    if (!range.intersectsNode(node)) continue
    const o = m.offsets[i]
    if (range.comparePoint(node, o) === 0 && range.comparePoint(node, o + 1) === 0) {
      if (s < 0) s = i
      e = i + 1
    }
  }
  if (s < 0) return null
  while (s < e && m.text[s] === ' ') s++
  while (e > s && m.text[e - 1] === ' ') e--
  if (e <= s) return null
  return {
    quote: m.text.slice(s, e),
    prefix: m.text.slice(Math.max(0, s - CONTEXT), s),
    suffix: m.text.slice(e, e + CONTEXT),
  }
}

function commonSuffix(a: string, b: string) {
  let n = 0
  while (n < a.length && n < b.length && a[a.length - 1 - n] === b[b.length - 1 - n]) n++
  return n
}
function commonPrefix(a: string, b: string) {
  let n = 0
  while (n < a.length && n < b.length && a[n] === b[n]) n++
  return n
}

function locate(m: TextModel, a: TextQuoteAnchor): [number, number] | null {
  const tryFind = (hay: string, quote: string, prefix: string, suffix: string) => {
    if (!quote) return null
    let best: [number, number] | null = null
    let bestScore = -1
    for (let i = hay.indexOf(quote); i >= 0; i = hay.indexOf(quote, i + 1)) {
      const score =
        commonSuffix(hay.slice(Math.max(0, i - prefix.length), i), prefix) +
        commonPrefix(hay.slice(i + quote.length, i + quote.length + suffix.length), suffix)
      if (score > bestScore) {
        bestScore = score
        best = [i, i + quote.length]
      }
    }
    return best
  }
  const q = norm(a.quote).trim()
  return (
    tryFind(m.text, q, norm(a.prefix), norm(a.suffix)) ??
    tryFind(m.text.toLowerCase(), q.toLowerCase(), norm(a.prefix).toLowerCase(), norm(a.suffix).toLowerCase())
  )
}

/**
 * Wrap the anchored passage in <mark class="anchor" data-thread="id">.
 * Returns the first mark, or null when the quote cannot be found.
 */
export function highlightAnchor(root: Element, a: TextQuoteAnchor, id: string, cls = ''): HTMLElement | null {
  const m = buildModel(root)
  const hit = locate(m, a)
  if (!hit) return null
  const [s, e] = hit
  // group character positions by text node
  const spans = new Map<Text, [number, number]>()
  for (let i = s; i < e; i++) {
    const node = m.nodes[i]
    const o = m.offsets[i]
    const cur = spans.get(node)
    if (cur) cur[1] = o + 1
    else spans.set(node, [o, o + 1])
  }
  let first: HTMLElement | null = null
  for (const [node, [from, to]] of spans) {
    if (!node.parentNode) continue
    let target = node
    if (from > 0) target = target.splitText(from)
    if (to - from < target.data.length) target.splitText(to - from)
    if (!target.data.trim()) continue
    const mark = document.createElement('mark')
    mark.className = `anchor ${cls}`.trim()
    mark.dataset.thread = id
    target.parentNode!.insertBefore(mark, target)
    mark.appendChild(target)
    first ??= mark
  }
  return first
}

/** Remove all anchor marks (before re-applying). */
export function clearAnchors(root: Element) {
  root.querySelectorAll('mark.anchor').forEach((mark) => {
    const parent = mark.parentNode!
    while (mark.firstChild) parent.insertBefore(mark.firstChild, mark)
    parent.removeChild(mark)
    parent.normalize()
  })
}

/** The block-level element that contains a node, direct child of root or its section body. */
export function blockOf(root: Element, node: Node): HTMLElement | null {
  let el: Node | null = node
  while (el && el.parentNode !== root) {
    const p: Node | null = el.parentNode
    if (p instanceof HTMLElement && p.classList.contains('lsec-body')) break
    el = p
  }
  return el instanceof HTMLElement ? el : null
}

const ATOMIC_CONTAINER = '.code-block, .table-wrap, aside.alert, blockquote'
const LEAF_BLOCK = new Set(['P', 'H1', 'H2', 'H3', 'H4', 'H5', 'H6', 'PRE', 'FIGURE', 'HR'])

function createSlot(): HTMLElement {
  const slot = document.createElement('div')
  slot.className = 'thread-slot no-anchor'
  return slot
}

function slotAfter(el: HTMLElement): HTMLElement {
  const next = el.nextElementSibling
  if (next instanceof HTMLElement && next.classList.contains('thread-slot')) return next
  const slot = createSlot()
  el.after(slot)
  return slot
}

/**
 * Find or insert a `.thread-slot` as close as possible to `node` while keeping
 * valid HTML (right after the paragraph/heading/alert/code/table, inside a tight
 * list item right below its text, or at the top of a section body for a heading).
 */
export function ensureThreadSlot(root: Element, node: Node): HTMLElement | null {
  const start = node instanceof HTMLElement ? node : node.parentElement
  if (!start || !root.contains(start)) return null

  // Highlight inside a collapsible section's <summary> heading: put slot at top of .lsec-body.
  const summary = start.closest('summary')
  if (summary && root.contains(summary)) {
    const body = summary.parentElement?.querySelector<HTMLElement>(':scope > .lsec-body')
    if (body) {
      const first = body.firstElementChild
      if (first instanceof HTMLElement && first.classList.contains('thread-slot')) return first
      const slot = createSlot()
      body.prepend(slot)
      return slot
    }
  }

  // Never split code blocks, tables, alerts, or blockquotes internally: place right after them.
  const atomic = start.closest<HTMLElement>(ATOMIC_CONTAINER)
  if (atomic && root.contains(atomic)) return slotAfter(atomic)

  // Walk up to the nearest leaf block (p, heading, pre, figure) or tight list item (li).
  let cur: HTMLElement | null = start
  while (cur && cur !== root && !cur.classList.contains('lsec-body')) {
    if (LEAF_BLOCK.has(cur.tagName)) return slotAfter(cur)
    if (cur.tagName === 'LI') {
      // Tight list item: put the slot inside <li>, right before any nested list.
      const nested = cur.querySelector<HTMLElement>(':scope > ul, :scope > ol')
      const before = nested ? nested.previousElementSibling : cur.lastElementChild
      if (before instanceof HTMLElement && before.classList.contains('thread-slot')) return before
      const slot = createSlot()
      if (nested) cur.insertBefore(slot, nested)
      else cur.appendChild(slot)
      return slot
    }
    cur = cur.parentElement
  }

  const fallback = blockOf(root, start)
  return fallback ? slotAfter(fallback) : null
}
