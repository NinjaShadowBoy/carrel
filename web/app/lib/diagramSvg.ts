import DOMPurify from 'dompurify'
import { mathReady, loadMath, loadedEngine, needsMath } from './mathAssets'
import { api } from '../api/client'
import type { DiagramCredit, GlossaryTerm, Lang, Text } from '../api/types'
import { resolveText } from './text'

export interface DiagramSidecar {
  labels?: Record<string, Text>
  terms?: Record<string, string>
  credits?: DiagramCredit[]
}

const SVG_NS = 'http://www.w3.org/2000/svg'
const XHTML_NS = 'http://www.w3.org/1999/xhtml'

export function sanitizeDiagramSvg(raw: string): string {
  return DOMPurify.sanitize(raw, {
    USE_PROFILES: { html: true, svg: true, svgFilters: true, mathMl: true },
    ADD_TAGS: ['style', 'animate', 'animateTransform', 'title', 'foreignObject', 'foreignobject', 'semantics', 'annotation'],
    HTML_INTEGRATION_POINTS: { foreignobject: true },
    FORBID_TAGS: [
      'script',
      'iframe',
      'object',
      'embed',
      'img',
      'audio',
      'video',
      'form',
      'input',
      'textarea',
      'select',
      'button',
      'base',
      'link',
      'meta',
    ],
    ADD_ATTR: [
      'data-carrel-engine',
      'data-carrel-theme',
      'data-label-id',
      'data-region',
      'data-term',
      'data-math',
      'xlink:href',
      'xmlns',
      'aria-hidden',
      'encoding',
    ],
  })
}

export interface HydrateOptions {
  lang: Lang
  primaryLang?: Lang
  sidecar?: DiagramSidecar | null
  mask?: string[]
  highlight?: string[]
  hotspotTargets?: string[]
  selectedRegion?: string | null
  correctRegion?: string | null
  paperMode?: boolean
}

export function hydrateDiagramSvg(
  rawSvg: string,
  opts: HydrateOptions,
): { html: string; adaptive: boolean } {
  const parser = new DOMParser()
  const doc = parser.parseFromString(rawSvg, 'image/svg+xml')
  const svg = doc.documentElement
  if (!svg || svg.nodeName.toLowerCase() !== 'svg' || doc.querySelector('parsererror')) {
    return { html: sanitizeDiagramSvg(rawSvg), adaptive: false }
  }

  const adaptive = svg.getAttribute('data-carrel-theme') === 'adaptive'
  inlineUses(svg)

  // PlantUML emits preserveAspectRatio="none" and inline style="width:..px;height:..px"
  // on the root <svg>, which overrides CSS width/height:auto and squishes diagrams
  // when constrained by max-height (lesson) or max-width (lightbox).
  const par = svg.getAttribute('preserveAspectRatio')
  if (!par || par.trim().toLowerCase() === 'none') {
    svg.setAttribute('preserveAspectRatio', 'xMidYMid meet')
  }
  const inlineStyle = svg.getAttribute('style')
  if (inlineStyle) {
    const cleaned = inlineStyle
      .replace(/\b(?:width|height)\s*:\s*[^;]+;?/gi, '')
      .trim()
    if (cleaned) svg.setAttribute('style', cleaned)
    else svg.removeAttribute('style')
  }

  const primary = opts.primaryLang ?? opts.lang
  const labels = opts.sidecar?.labels
  const terms = opts.sidecar?.terms

  // Attach glossary term IDs from sidecar if not already present on elements
  if (terms) {
    for (const [id, termId] of Object.entries(terms)) {
      if (!termId) continue
      const targets = svg.querySelectorAll(`[data-label-id="${cssEscape(id)}"], [data-region="${cssEscape(id)}"]`)
      for (const el of targets) {
        if (!el.getAttribute('data-term')) {
          el.setAttribute('data-term', termId)
        }
      }
    }
  }

  // Bilingual label swap
  if (labels) {
    const labelEls = svg.querySelectorAll('[data-label-id]')
    for (const el of labelEls) {
      const id = el.getAttribute('data-label-id')
      if (!id || !(id in labels)) continue
      const resolved = resolveText(labels[id], opts.lang, primary).text
      if (!resolved) continue
      const textEl = el.tagName.toLowerCase() === 'text' ? el : el.querySelector('text')
      if (textEl) {
        textEl.textContent = resolved
        if (/\$[^$]+\$/.test(resolved)) {
          textEl.setAttribute('data-math', resolved)
        }
      }
    }
  }

  // Exam masking: wildcard "*" hides all [data-label-id] nodes cleanly (for hotspot);
  // explicit IDs are replaced with numbered pins 1..N (for label_diagram).
  const maskList = opts.mask ?? []
  const maskedSet = new Set<string>()
  if (maskList.length > 0) {
    if (maskList.includes('*')) {
      for (const el of Array.from(svg.querySelectorAll('[data-label-id]'))) {
        const id = el.getAttribute('data-label-id')
        if (id) maskedSet.add(id)
        el.remove()
      }
    } else {
      maskList.forEach((id, idx) => {
        maskedSet.add(id)
        const el = svg.querySelector(`[data-label-id="${cssEscape(id)}"]`)
        if (el) replaceWithPin(doc, el, idx + 1)
      })
    }
  }

  // Highlight regions
  if (opts.highlight?.length) {
    for (const rid of opts.highlight) {
      const regions = svg.querySelectorAll(`[data-region="${cssEscape(rid)}"]`)
      for (const r of regions) {
        r.classList.add('carrel-diag-highlight')
      }
    }
  }

  // Hotspot interactive & review state classes
  if (opts.hotspotTargets?.length) {
    for (const rid of opts.hotspotTargets) {
      const regions = svg.querySelectorAll(`[data-region="${cssEscape(rid)}"]`)
      for (const r of regions) {
        if (!opts.paperMode) {
          r.classList.add('carrel-hotspot-target')
        }
        if (opts.correctRegion) {
          if (rid === opts.correctRegion) {
            r.classList.add('carrel-hotspot-correct')
          } else if (rid === opts.selectedRegion) {
            r.classList.add('carrel-hotspot-wrong')
          }
        } else if (rid === opts.selectedRegion) {
          r.classList.add('carrel-hotspot-selected')
        }
      }
    }
  }

  // KaTeX math hydration on non-masked [data-math] text elements
  const mathEls = svg.querySelectorAll('text[data-math]')
  for (const el of mathEls) {
    const lid = el.getAttribute('data-label-id')
    if (lid && maskedSet.has(lid)) continue
    const rawMath = el.getAttribute('data-math') || el.textContent || ''
    if (!rawMath.includes('$')) continue
    upgradeTextWithKatex(doc, el, rawMath)
  }

  const serialized = new XMLSerializer().serializeToString(svg)
  const html = sanitizeDiagramSvg(serialized)
  return { html, adaptive }
}

/**
 * WaveDrom draws every signal with `<use>`, which the sanitizer removes because
 * it can load other files. Copies of the same drawing's own shapes are safe.
 */
function inlineUses(svg: Element) {
  for (const use of Array.from(svg.querySelectorAll('use'))) {
    const href = use.getAttribute('href') ?? use.getAttributeNS('http://www.w3.org/1999/xlink', 'href')
    const source = href?.startsWith('#') ? svg.querySelector(`[id="${cssEscape(href.slice(1))}"]`) : null
    if (!source || source.contains(use) || source.querySelector('use')) continue
    const copy = source.cloneNode(true) as Element
    copy.removeAttribute('id')
    const holder = svg.ownerDocument.createElementNS(SVG_NS, 'g')
    const x = use.getAttribute('x')
    const y = use.getAttribute('y')
    const move = x || y ? `translate(${Number(x) || 0},${Number(y) || 0})` : ''
    const transform = [use.getAttribute('transform'), move].filter(Boolean).join(' ')
    if (transform) holder.setAttribute('transform', transform)
    holder.appendChild(copy)
    use.replaceWith(holder)
  }
}

function replaceWithPin(doc: Document, el: Element, num: number) {
  const textEl = el.tagName.toLowerCase() === 'text' ? el : el.querySelector('text')
  const x = parseFloat(textEl?.getAttribute('x') ?? el.getAttribute('x') ?? '0')
  const y = parseFloat(textEl?.getAttribute('y') ?? el.getAttribute('y') ?? '0')
  const transform = el.getAttribute('transform')

  const g = doc.createElementNS(SVG_NS, 'g')
  g.setAttribute('class', 'carrel-mask-pin')
  if (transform && el.tagName.toLowerCase() !== 'text') {
    g.setAttribute('transform', transform)
  }

  const circle = doc.createElementNS(SVG_NS, 'circle')
  circle.setAttribute('cx', String(x))
  circle.setAttribute('cy', String(y - 4))
  circle.setAttribute('r', '11')
  circle.setAttribute('fill', 'var(--diag-accent, #2563eb)')
  circle.setAttribute('stroke', 'var(--diag-bg, #ffffff)')
  circle.setAttribute('stroke-width', '2')

  const label = doc.createElementNS(SVG_NS, 'text')
  label.setAttribute('x', String(x))
  label.setAttribute('y', String(y))
  label.setAttribute('text-anchor', 'middle')
  label.setAttribute('fill', '#ffffff')
  label.setAttribute('font-size', '12')
  label.setAttribute('font-weight', '700')
  label.setAttribute('font-family', 'var(--diag-font-sans, system-ui, sans-serif)')
  label.textContent = String(num)

  g.appendChild(circle)
  g.appendChild(label)
  el.replaceWith(g)
}

function escapeHtml(s: string): string {
  return s.replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]!)
}

function upgradeTextWithKatex(doc: Document, el: Element, raw: string) {
  if (needsMath(raw)) {
    void loadMath().then(() => { mathReady.value = true })
    return // keep the original text; the computed re-runs when math is ready
  }
  const k = loadedEngine()
  if (!k) return
  try {
    let rendered = ''
    let last = 0
    const re = /\$([^$]+)\$/g
    let match: RegExpExecArray | null
    while ((match = re.exec(raw)) !== null) {
      if (match.index > last) rendered += escapeHtml(raw.slice(last, match.index))
      rendered += k.renderToString(match[1]!.trim(), { throwOnError: false, displayMode: false })
      last = re.lastIndex
    }
    if (last < raw.length) rendered += escapeHtml(raw.slice(last))

    const x = parseFloat(el.getAttribute('x') ?? '0')
    const y = parseFloat(el.getAttribute('y') ?? '0')
    const anchor = el.getAttribute('text-anchor') ?? 'start'
    const fontSize = parseFloat(el.getAttribute('font-size') ?? '13') || 13
    const rawFill = el.getAttribute('fill') ?? 'var(--diag-ink, #18181b)'
    const fill = /^[#a-zA-Z0-9(),.\s%-]+$/.test(rawFill) ? rawFill : 'var(--diag-ink, #18181b)'

    const width = Math.max(80, raw.length * fontSize * 0.75)
    const height = Math.max(24, fontSize * 2)
    let fx = x
    if (anchor === 'middle') fx = x - width / 2
    else if (anchor === 'end') fx = x - width

    const fo = doc.createElementNS(SVG_NS, 'foreignObject')
    fo.setAttribute('x', String(fx))
    fo.setAttribute('y', String(y - fontSize * 1.1))
    fo.setAttribute('width', String(width))
    fo.setAttribute('height', String(height))
    fo.setAttribute('class', 'carrel-diag-math')
    const lid = el.getAttribute('data-label-id')
    if (lid) fo.setAttribute('data-label-id', lid)
    const term = el.getAttribute('data-term')
    if (term) fo.setAttribute('data-term', term)

    const div = doc.createElementNS(XHTML_NS, 'div')
    div.setAttribute(
      'style',
      `font-size:${fontSize}px;line-height:1.2;color:${fill};text-align:${
        anchor === 'middle' ? 'center' : anchor === 'end' ? 'right' : 'left'
      };white-space:nowrap;`,
    )
    div.innerHTML = rendered
    fo.appendChild(div)
    el.replaceWith(fo)
  } catch {
    // Graceful fallback: keep original text element
  }
}

function cssEscape(v: string): string {
  return v.replace(/["\\]/g, '\\$&')
}

// Per-course glossary cache for hover popovers
const glossaryCache = new Map<string, Promise<Map<string, GlossaryTerm>>>()

export function getCourseGlossary(course: string): Promise<Map<string, GlossaryTerm>> {
  let pending = glossaryCache.get(course)
  if (!pending) {
    pending = api
      .glossary(course)
      .then((g) => {
        const m = new Map<string, GlossaryTerm>()
        for (const t of g.terms ?? []) m.set(t.id, t)
        return m
      })
      .catch(() => new Map<string, GlossaryTerm>())
    glossaryCache.set(course, pending)
  }
  return pending
}
