import type { Lang, Text } from '../../api/types'
import { resolveText } from '../text'

export interface ChemMolecule {
  id?: string
  smiles: string
  name?: Text
  label?: Text
  label_id?: string
  formula?: string
  coeff?: string | number
  term?: string
}

export interface ChemArrow {
  style?: 'forward' | 'equilibrium' | 'resonance' | 'retro' | 'retrosynthesis' | string
  above?: Text
  below?: Text
  above_label_id?: string
  below_label_id?: string
}

export interface ChemStep {
  reactants?: ChemMolecule[]
  products?: ChemMolecule[]
  arrow?: ChemArrow
}

export interface ChemSpec {
  layout?: 'molecule' | 'reaction'
  smiles?: string
  name?: Text
  label?: Text
  label_id?: string
  formula?: string
  term?: string
  molecules?: ChemMolecule[]
  reactants?: ChemMolecule[]
  products?: ChemMolecule[]
  arrow?: ChemArrow
  steps?: ChemStep[]
}

export interface ChemFigureInput {
  title?: Text
  labels?: Record<string, Text>
  terms?: Record<string, string>
  spec?: unknown
}

const SVG_NS = 'http://www.w3.org/2000/svg'

interface DrawnMolecule {
  inner: string
  vbX: number
  vbY: number
  vbW: number
  vbH: number
}

function escapeXml(s: string): string {
  return s
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;')
}

/** One heavy atom has no skeleton to draw: SmilesDrawer would write water as "OH2". */
const SMALL_MOLECULES: Record<string, string> = {
  O: 'H2O', '[OH2]': 'H2O', N: 'NH3', C: 'CH4', S: 'H2S', Cl: 'HCl', Br: 'HBr', F: 'HF', I: 'HI',
  '[H][H]': 'H2', '[H]O[H]': 'H2O',
}

const ATOM_COLOURS: Record<string, string> = { O: '#dc2626', N: '#2563eb', S: '#d97706', F: '#059669', Cl: '#059669', Br: '#0d9488', I: '#7c3aed' }

export function drawFormula(formula: string): DrawnMolecule {
  const parts = formula.match(/[A-Z][a-z]?|\d+/g) ?? []
  const text = parts
    .map((part, i) => {
      if (/\d/.test(part)) return `<tspan dy="3" font-size="8" fill="var(--diag-ink, #18181b)">${part}</tspan>`
      const back = i > 0 && /\d/.test(parts[i - 1]!) ? ' dy="-3"' : ''
      return `<tspan${back} fill="${ATOM_COLOURS[part] ?? 'var(--diag-ink, #18181b)'}">${part}</tspan>`
    })
    .join('')
  return {
    inner: `<text x="30" y="24" text-anchor="middle" font-size="11" font-family="var(--diag-font-sans, system-ui, sans-serif)">${text}</text>`,
    vbX: 0, vbY: 0, vbW: 60, vbH: 40,
  }
}

/** Molecules side by side share one scale, so bonds and letters match. */
function sharedScale(drawn: DrawnMolecule[], slotW: number, slotH: number): number {
  return Math.min(2.4, ...drawn.map(d => Math.min((slotW - 22) / d.vbW, slotH / d.vbH)))
}

/**
 * Rewrites neutral carbon/bond/background colors from SmilesDrawer output into
 * Carrel's adaptive CSS tokens while preserving semantic heteroatom colors.
 */
export function adaptChemMarkup(markup: string): string {
  // SmilesDrawer hides bonds behind atom names with a mask, where white means
  // "show" and black means "hide". Recolouring a mask would erase every bond.
  return markup
    .split(/(<mask\b[\s\S]*?<\/mask>)/i)
    .map((part, i) => (i % 2 ? part : adaptColours(part)))
    .join('')
}

function adaptColours(markup: string): string {
  // Remove full-canvas opaque background rects if emitted
  let out = markup.replace(
    /<rect\b[^>]*fill="(?:#fff|#ffffff|white|rgb\(255,\s*255,\s*255\))"[^>]*>(?:\s*<\/rect>)?/gi,
    '',
  )
  // Neutral dark ink -> adaptive --diag-ink
  out = out.replace(
    /(fill|stroke|stop-color)="(#000000|#000|#111111|#111|#222222|#222|#18181b|black|rgb\(0,\s*0,\s*0\)|rgb\(34,\s*34,\s*34\))"/gi,
    '$1="var(--diag-ink, #18181b)"',
  )
  out = out.replace(
    /(fill|stroke|stop-color):\s*(#000000|#000|#111111|#111|#222222|#222|#18181b|black)/gi,
    '$1:var(--diag-ink, #18181b)',
  )
  // Remaining white fills -> transparent
  out = out.replace(/(fill|stroke)="(#ffffff|#fff|white)"/gi, '$1="transparent"')
  return out
}

function parseViewBox(svgEl: SVGSVGElement, fallbackW: number, fallbackH: number): [number, number, number, number] {
  const vb = svgEl.getAttribute('viewBox')
  if (vb) {
    const parts = vb
      .trim()
      .split(/[\s,]+/)
      .map((n) => Number.parseFloat(n))
    if (parts.length === 4 && parts.every((n) => Number.isFinite(n)) && parts[2] > 0 && parts[3] > 0) {
      return [parts[0], parts[1], parts[2], parts[3]]
    }
  }
  const w = Number.parseFloat(svgEl.getAttribute('width') ?? '') || fallbackW
  const h = Number.parseFloat(svgEl.getAttribute('height') ?? '') || fallbackH
  return [0, 0, w, h]
}

function resolveMaybeLabel(
  inline: Text | undefined,
  labelId: string | undefined,
  labels: Record<string, Text> | undefined,
  lang: Lang,
  primaryLang: Lang,
): string {
  if (labelId && labels && labelId in labels) {
    const t = resolveText(labels[labelId], lang, primaryLang).text
    if (t) return t
  }
  if (inline) return resolveText(inline, lang, primaryLang).text
  return ''
}

function renderTextAttrs(opts: { labelId?: string; term?: string; text: string }): string {
  const attrs: string[] = []
  if (opts.labelId) attrs.push(`data-label-id="${escapeXml(opts.labelId)}"`)
  if (opts.term) attrs.push(`data-term="${escapeXml(opts.term)}"`)
  if (/\$[^$]+\$/.test(opts.text)) attrs.push(`data-math="${escapeXml(opts.text)}"`)
  return attrs.length ? ' ' + attrs.join(' ') : ''
}

function wrapChemLabel(text: string, maxChars: number): string[] {
  const clean = text.trim()
  if (!clean) return []
  if (clean.length <= maxChars) return [clean]
  const words = clean.split(/\s+/)
  const lines: string[] = []
  let cur = ''
  for (const w of words) {
    if (!cur) {
      cur = w
    } else if (cur.length + 1 + w.length <= maxChars) {
      cur += ' ' + w
    } else {
      lines.push(cur)
      cur = w
      if (lines.length === 1) break
    }
  }
  if (lines.length === 1) {
    const rest = clean.slice(lines[0].length).trim()
    if (rest) lines.push(rest.length > maxChars + 4 ? rest.slice(0, maxChars + 3) + '…' : rest)
  } else if (cur) {
    lines.push(cur)
  }
  return lines
}

function measureArrowWidth(
  arrow: ChemArrow | undefined,
  labels: Record<string, Text> | undefined,
  lang: Lang,
  primaryLang: Lang,
): number {
  const above = resolveMaybeLabel(arrow?.above, arrow?.above_label_id, labels, lang, primaryLang)
  const below = resolveMaybeLabel(arrow?.below, arrow?.below_label_id, labels, lang, primaryLang)
  const maxChars = Math.max(above.length, below.length)
  return Math.max(108, Math.min(240, maxChars * 7.2 + 30))
}

function renderReactionArrow(
  x: number,
  cy: number,
  width: number,
  arrow: ChemArrow | undefined,
  labels: Record<string, Text> | undefined,
  lang: Lang,
  primaryLang: Lang,
): string {
  const style = (arrow?.style ?? 'forward').toLowerCase()
  const x1 = x + 6
  const x2 = x + width - 6
  const parts: string[] = []

  const ink = 'var(--diag-ink, #18181b)'
  const muted = 'var(--diag-muted, #67676f)'

  if (style === 'equilibrium' || style === '⇌') {
    // Top right-pointing harpoon + bottom left-pointing harpoon
    parts.push(
      `<line x1="${x1}" y1="${cy - 4}" x2="${x2}" y2="${cy - 4}" stroke="${ink}" stroke-width="1.8" stroke-linecap="round"/>`,
      `<path d="M ${x2 - 8} ${cy - 9} L ${x2} ${cy - 4}" fill="none" stroke="${ink}" stroke-width="1.8" stroke-linecap="round"/>`,
      `<line x1="${x1}" y1="${cy + 4}" x2="${x2}" y2="${cy + 4}" stroke="${ink}" stroke-width="1.8" stroke-linecap="round"/>`,
      `<path d="M ${x1 + 8} ${cy + 9} L ${x1} ${cy + 4}" fill="none" stroke="${ink}" stroke-width="1.8" stroke-linecap="round"/>`,
    )
  } else if (style === 'resonance' || style === '↔') {
    parts.push(
      `<line x1="${x1}" y1="${cy}" x2="${x2}" y2="${cy}" stroke="${ink}" stroke-width="1.8" stroke-linecap="round"/>`,
      `<path d="M ${x1 + 8} ${cy - 5} L ${x1} ${cy} L ${x1 + 8} ${cy + 5}" fill="none" stroke="${ink}" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>`,
      `<path d="M ${x2 - 8} ${cy - 5} L ${x2} ${cy} L ${x2 - 8} ${cy + 5}" fill="none" stroke="${ink}" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>`,
    )
  } else if (style === 'retro' || style === 'retrosynthesis' || style === '⇒') {
    parts.push(
      `<line x1="${x1}" y1="${cy - 3}" x2="${x2 - 6}" y2="${cy - 3}" stroke="${ink}" stroke-width="1.6" stroke-linecap="round"/>`,
      `<line x1="${x1}" y1="${cy + 3}" x2="${x2 - 6}" y2="${cy + 3}" stroke="${ink}" stroke-width="1.6" stroke-linecap="round"/>`,
      `<path d="M ${x2 - 10} ${cy - 7} L ${x2} ${cy} L ${x2 - 10} ${cy + 7}" fill="none" stroke="${ink}" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>`,
    )
  } else {
    // Standard forward arrow →
    parts.push(
      `<line x1="${x1}" y1="${cy}" x2="${x2}" y2="${cy}" stroke="${ink}" stroke-width="1.8" stroke-linecap="round"/>`,
      `<path d="M ${x2 - 8} ${cy - 5} L ${x2} ${cy} L ${x2 - 8} ${cy + 5}" fill="none" stroke="${ink}" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>`,
    )
  }

  const cx = x + width / 2
  const above = resolveMaybeLabel(arrow?.above, arrow?.above_label_id, labels, lang, primaryLang)
  const below = resolveMaybeLabel(arrow?.below, arrow?.below_label_id, labels, lang, primaryLang)

  if (above) {
    const attrs = renderTextAttrs({ labelId: arrow?.above_label_id, text: above })
    parts.push(
      `<text x="${cx}" y="${cy - 14}" text-anchor="middle" fill="${muted}" font-size="12" font-family="var(--diag-font-sans, system-ui, sans-serif)"${attrs}>${escapeXml(above)}</text>`,
    )
  }
  if (below) {
    const attrs = renderTextAttrs({ labelId: arrow?.below_label_id, text: below })
    parts.push(
      `<text x="${cx}" y="${cy + 22}" text-anchor="middle" fill="${muted}" font-size="12" font-family="var(--diag-font-sans, system-ui, sans-serif)"${attrs}>${escapeXml(below)}</text>`,
    )
  }

  return parts.join('')
}

export async function renderChem(
  fig: ChemFigureInput,
  lang: Lang,
  primaryLang: Lang,
): Promise<string> {
  if (typeof document === 'undefined') {
    throw new Error('chem engine requires a browser DOM')
  }

  // Lazy-load smiles-drawer only when a chem figure is rendered.
  const mod = await import('smiles-drawer')
  const SmilesDrawer = mod.default ?? (mod as unknown as typeof mod.default)

  const spec = (fig.spec ?? {}) as ChemSpec
  const layout = spec.layout ?? (spec.reactants || spec.products || spec.steps ? 'reaction' : 'molecule')

  const drawSmiles = async (smiles: string, width: number, height: number): Promise<DrawnMolecule> => {
    const formula = SMALL_MOLECULES[smiles.trim()]
    if (formula) return drawFormula(formula)
    const tree = await new Promise<unknown>((resolve, reject) => {
      SmilesDrawer.parse(
        smiles,
        (parsed) => resolve(parsed),
        (err) => reject(err instanceof Error ? err : new Error(String(err))),
      )
    })

    const drawer = new SmilesDrawer.SvgDrawer({
      width,
      height,
      padding: 14,
      bondThickness: 1.6,
      bondLength: 18,
      shortBondLength: 0.82,
      bondSpacing: 0.18 * 18,
      fontSizeLarge: 11,
      fontSizeSmall: 7,
      compactDrawing: false,
      themes: {
        carrel: {
          C: '#18181b',
          O: '#dc2626',
          N: '#2563eb',
          F: '#059669',
          CL: '#059669',
          BR: '#0d9488',
          I: '#7c3aed',
          P: '#ea580c',
          S: '#d97706',
          B: '#d97706',
          SI: '#64748b',
          H: '#18181b',
          BACKGROUND: '#ffffff',
        },
      },
    })

    const svgEl = document.createElementNS(SVG_NS, 'svg')
    svgEl.setAttribute('width', String(width))
    svgEl.setAttribute('height', String(height))
    drawer.draw(tree, svgEl, 'carrel')

    const [vbX, vbY, vbW, vbH] = parseViewBox(svgEl, width, height)
    const inner = adaptChemMarkup(svgEl.innerHTML)
    return { inner, vbX, vbY, vbW, vbH }
  }

  const titleText = fig.title ? resolveText(fig.title, lang, primaryLang).text : ''
  const titleOffset = titleText ? 34 : 0
  const padX = 24
  const padY = 18

  const renderMoleculeSlot = (
    mol: ChemMolecule,
    drawn: DrawnMolecule,
    x: number,
    y: number,
    slotW: number,
    slotH: number,
    maxScale: number,
  ): string => {
    const parts: string[] = []
    const coeffText = mol.coeff != null && String(mol.coeff).trim() !== '' ? String(mol.coeff).trim() : ''
    const coeffW = coeffText ? 22 : 0
    const drawW = slotW - coeffW
    const scale = Math.min(maxScale, drawW / drawn.vbW, slotH / drawn.vbH)
    const renderedW = drawn.vbW * scale
    const renderedH = drawn.vbH * scale
    const tx = x + coeffW + (drawW - renderedW) / 2 - drawn.vbX * scale
    const ty = y + (slotH - renderedH) / 2 - drawn.vbY * scale

    const groupAttrs: string[] = []
    if (mol.id) groupAttrs.push(`data-region="${escapeXml(mol.id)}"`)
    const termId = mol.term ?? (mol.id ? fig.terms?.[mol.id] : undefined)
    if (termId) groupAttrs.push(`data-term="${escapeXml(termId)}"`)

    parts.push(`<g${groupAttrs.length ? ' ' + groupAttrs.join(' ') : ''}>`)
    if (coeffText) {
      parts.push(
        `<text x="${x + 10}" y="${y + slotH / 2 + 5}" text-anchor="middle" fill="var(--diag-ink, #18181b)" font-size="16" font-weight="600" font-family="var(--diag-font-sans, system-ui, sans-serif)">${escapeXml(coeffText)}</text>`,
      )
    }
    parts.push(`<g transform="translate(${tx.toFixed(2)}, ${ty.toFixed(2)}) scale(${scale.toFixed(4)})">${drawn.inner}</g>`)

    const labelId = mol.label_id ?? mol.id
    const labelText = resolveMaybeLabel(mol.label ?? mol.name, labelId, fig.labels, lang, primaryLang)
    const cx = x + coeffW + drawW / 2
    let textY = y + slotH + 16
    if (labelText) {
      const attrs = renderTextAttrs({ labelId, term: termId, text: labelText })
      const maxChars = Math.max(16, Math.floor((slotW - 10) / 7.2))
      const lines = wrapChemLabel(labelText, maxChars)
      if (lines.length <= 1) {
        parts.push(
          `<text x="${cx}" y="${textY}" text-anchor="middle" fill="var(--diag-ink, #18181b)" font-size="13" font-weight="500" font-family="var(--diag-font-sans, system-ui, sans-serif)"${attrs}>${escapeXml(labelText)}</text>`,
        )
        textY += 16
      } else {
        const tspans = lines
          .map((ln, idx) => (idx === 0 ? escapeXml(ln) : `<tspan x="${cx}" dy="15">${escapeXml(ln)}</tspan>`))
          .join('')
        parts.push(
          `<text x="${cx}" y="${textY}" text-anchor="middle" fill="var(--diag-ink, #18181b)" font-size="12.5" font-weight="500" font-family="var(--diag-font-sans, system-ui, sans-serif)"${attrs}>${tspans}</text>`,
        )
        textY += 15 * lines.length + 2
      }
    }
    if (mol.formula) {
      const attrs = renderTextAttrs({ text: mol.formula })
      parts.push(
        `<text x="${cx}" y="${textY}" text-anchor="middle" fill="var(--diag-muted, #67676f)" font-size="11.5" font-family="var(--diag-font-mono, ui-monospace, monospace)"${attrs}>${escapeXml(mol.formula)}</text>`,
      )
    }
    parts.push('</g>')
    return parts.join('')
  }

  const bodyParts: string[] = []
  let totalW = 360
  let totalH = 220

  if (layout === 'reaction') {
    const steps: ChemStep[] =
      spec.steps && spec.steps.length > 0
        ? spec.steps
        : [{ reactants: spec.reactants ?? [], products: spec.products ?? [], arrow: spec.arrow }]

    const molW = 190
    const molH = 140
    const plusW = 28
    const rowGap = 28
    const captionH = 52

    let maxRowW = 0
    const rowEls: string[] = []
    let curY = padY + titleOffset

    for (const step of steps) {
      const reactants = step.reactants ?? []
      const products = step.products ?? []
      const arrowW = measureArrowWidth(step.arrow, fig.labels, lang, primaryLang)
      const [drawnR, drawnP] = await Promise.all([
        Promise.all(reactants.map((m) => drawSmiles(m.smiles, molW, molH))),
        Promise.all(products.map((m) => drawSmiles(m.smiles, molW, molH))),
      ])

      const scale = sharedScale([...drawnR, ...drawnP], molW, molH)
      const rCount = reactants.length
      const pCount = products.length
      const rowW =
        rCount * molW +
        Math.max(0, rCount - 1) * plusW +
        arrowW +
        pCount * molW +
        Math.max(0, pCount - 1) * plusW
      if (rowW > maxRowW) maxRowW = rowW

      let curX = padX
      const cy = curY + molH / 2

      reactants.forEach((m, i) => {
        if (i > 0) {
          rowEls.push(
            `<text x="${curX + plusW / 2}" y="${cy + 5}" text-anchor="middle" fill="var(--diag-muted, #67676f)" font-size="18" font-weight="500" font-family="var(--diag-font-sans, system-ui, sans-serif)">+</text>`,
          )
          curX += plusW
        }
        rowEls.push(renderMoleculeSlot(m, drawnR[i], curX, curY, molW, molH, scale))
        curX += molW
      })

      rowEls.push(renderReactionArrow(curX, cy, arrowW, step.arrow, fig.labels, lang, primaryLang))
      curX += arrowW

      products.forEach((m, i) => {
        if (i > 0) {
          rowEls.push(
            `<text x="${curX + plusW / 2}" y="${cy + 5}" text-anchor="middle" fill="var(--diag-muted, #67676f)" font-size="18" font-weight="500" font-family="var(--diag-font-sans, system-ui, sans-serif)">+</text>`,
          )
          curX += plusW
        }
        rowEls.push(renderMoleculeSlot(m, drawnP[i], curX, curY, molW, molH, scale))
        curX += molW
      })

      curY += molH + captionH + rowGap
    }

    totalW = Math.max(360, maxRowW + padX * 2)
    totalH = curY - rowGap + padY
    bodyParts.push(...rowEls)
  } else {
    // Molecule layout (single molecule or side-by-side list)
    const mols: ChemMolecule[] =
      spec.molecules && spec.molecules.length > 0
        ? spec.molecules
        : spec.smiles
          ? [
              {
                id: 'mol-0',
                smiles: spec.smiles,
                name: spec.name,
                label: spec.label,
                label_id: spec.label_id,
                formula: spec.formula,
                term: spec.term,
              },
            ]
          : []

    if (mols.length === 0) {
      throw new Error('chem spec missing smiles or molecules')
    }

    const slotW = mols.length === 1 ? 300 : 220
    const slotH = mols.length === 1 ? 210 : 165
    const gap = 24
    const drawn = await Promise.all(mols.map((m) => drawSmiles(m.smiles, slotW, slotH)))
    const hasCaption = mols.some((m) => m.label || m.name || m.label_id || m.formula)
    const captionH = hasCaption ? 52 : 0

    const scale = sharedScale(drawn, slotW, slotH)
    let curX = padX
    const startY = padY + titleOffset
    mols.forEach((m, i) => {
      bodyParts.push(renderMoleculeSlot(m, drawn[i], curX, startY, slotW, slotH, scale))
      curX += slotW + gap
    })

    totalW = mols.length * slotW + Math.max(0, mols.length - 1) * gap + padX * 2
    totalH = startY + slotH + captionH + padY
  }

  const titleEl = titleText
    ? `<text x="${(totalW / 2).toFixed(1)}" y="${padY + 14}" text-anchor="middle" fill="var(--diag-ink, #18181b)" font-size="15" font-weight="600" font-family="var(--diag-font-sans, system-ui, sans-serif)">${escapeXml(titleText)}</text>`
    : ''

  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${Math.ceil(totalW)} ${Math.ceil(totalH)}" data-carrel-engine="chem" data-carrel-theme="adaptive">${titleEl}${bodyParts.join('')}</svg>`
}
