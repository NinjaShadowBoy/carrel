import type { Lang, Text } from '../../api/types'
import { resolveText } from '../text'

export interface WaveFigureInput {
  title?: Text
  spec?: unknown
}

function isPlainObject(v: unknown): v is Record<string, unknown> {
  return typeof v === 'object' && v !== null && !Array.isArray(v)
}

function postProcessWaveSvg(svg: string): string {
  // Tag root <svg> as Carrel adaptive wave diagram
  let out = svg.replace(
    /<svg\b([^>]*)>/i,
    (_m, attrs: string) =>
      `<svg${attrs} data-carrel-engine="wave" data-carrel-theme="adaptive">`,
  )

  // Rewrite black strokes/fills/CSS colors to adaptive --diag-ink
  out = out.replace(
    /(fill|stroke)="(#000000|#000|#111111|#111|black|rgb\(0,\s*0,\s*0\))"/gi,
    '$1="var(--diag-ink, #18181b)"',
  )
  out = out.replace(
    /(fill|stroke):\s*(#000000|#000|#111111|#111|black|rgb\(0,\s*0,\s*0\))/gi,
    '$1:var(--diag-ink, #18181b)',
  )

  // Rewrite white backgrounds/fills to adaptive --diag-surface
  out = out.replace(
    /(fill|stroke)="(#ffffff|#fff|white|rgb\(255,\s*255,\s*255\))"/gi,
    '$1="var(--diag-surface, #fafafa)"',
  )
  out = out.replace(
    /(fill|stroke):\s*(#ffffff|#fff|white|rgb\(255,\s*255,\s*255\))/gi,
    '$1:var(--diag-surface, #fafafa)',
  )

  // Subtle grid/gray strokes -> adaptive --diag-rule-strong
  out = out.replace(
    /(stroke)="(#[89a-f]{3}|#888888|#aaaaaa|#cccccc|gray)"/gi,
    '$1="var(--diag-rule-strong, #d4d4d8)"',
  )

  return out
}

function escapeXml(s: string): string {
  return s
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;')
}

function injectWaveTitle(svg: string, titleText: string): string {
  if (!titleText) return svg
  const vbMatch = /\bviewBox="([^"]+)"/i.exec(svg)
  if (!vbMatch) return svg
  const parts = vbMatch[1].trim().split(/[\s,]+/).map(Number)
  if (parts.length !== 4 || parts.some((n) => !Number.isFinite(n))) return svg
  const [minX, minY, w, h] = parts
  const titleH = 28
  const newMinY = minY - titleH
  const newH = h + titleH
  let out = svg.replace(/\bviewBox="[^"]+"/i, `viewBox="${minX} ${newMinY} ${w} ${newH}"`)
  out = out.replace(/\bheight="([0-9.]+)"/i, (_m, hv: string) => `height="${Number(hv) + titleH}"`)
  const titleEl = `<text x="${(minX + w / 2).toFixed(1)}" y="${(minY - 8).toFixed(1)}" text-anchor="middle" font-size="14" font-weight="600" font-family="var(--diag-font-sans, system-ui, sans-serif)" fill="var(--diag-ink, #18181b)">${escapeXml(titleText)}</text>`
  return out.replace(/(<svg\b[^>]*>)/i, `$1${titleEl}`)
}

export async function renderWave(
  fig: WaveFigureInput,
  lang: Lang,
  primaryLang: Lang,
): Promise<string> {
  const rawSpec = fig.spec
  if (!isPlainObject(rawSpec)) {
    throw new Error('wave spec must be a JSON object')
  }

  const src: Record<string, unknown> = { ...rawSpec }
  if (!src.signal && !src.reg && !src.assign) {
    throw new Error('wave spec must contain "signal", "reg", or "assign"')
  }

  const titleText = fig.title ? resolveText(fig.title, lang, primaryLang).text : ''
  // Inject figure title into WaveDrom head if not already present on signal diagrams
  let needOuterTitle = false
  if (titleText) {
    if (src.signal && !src.head) {
      src.head = { text: titleText }
    } else if (!src.signal) {
      needOuterTitle = true
    }
  }

  // Lazy-load wavedrom only when a wave figure is rendered.
  const mod = await import('wavedrom')
  const wd = (mod.default ?? mod) as {
    renderAny: (index: number, source: Record<string, unknown>, waveSkin: unknown) => unknown
    waveSkin: unknown
    onml: { stringify: (tree: unknown) => string }
  }

  const ml = wd.renderAny(0, src, wd.waveSkin)
  const svg = wd.onml.stringify(ml)
  if (!svg || !svg.includes('<svg')) {
    throw new Error('wavedrom did not produce an SVG element')
  }
  const processed = postProcessWaveSvg(svg)
  return needOuterTitle ? injectWaveTitle(processed, titleText) : processed
}
