import type { Lang, Text } from '../../api/types'
import { resolveText } from '../text'

export interface ChartFigureInput {
  title?: Text
  spec?: unknown
}

const CARREL_CATEGORY_PALETTE = [
  '#2563eb',
  '#059669',
  '#d97706',
  '#7c3aed',
  '#e11d48',
  '#0891b2',
]

/**
 * Defensively rejects any remote `data.url` anywhere inside a Vega-Lite spec
 * so offline/local-first privacy guarantees are never violated.
 */
function assertNoRemoteDataUrl(node: unknown): void {
  if (!node || typeof node !== 'object') return
  if (Array.isArray(node)) {
    for (const item of node) assertNoRemoteDataUrl(item)
    return
  }
  const obj = node as Record<string, unknown>
  if (obj.data && typeof obj.data === 'object' && !Array.isArray(obj.data)) {
    const dataObj = obj.data as Record<string, unknown>
    if (typeof dataObj.url === 'string' && dataObj.url.trim() !== '') {
      throw new Error('chart spec must use inline data.values (remote data.url is not allowed)')
    }
  }
  for (const key of ['layer', 'hconcat', 'vconcat', 'concat']) {
    if (Array.isArray(obj[key])) assertNoRemoteDataUrl(obj[key])
  }
  if (obj.spec && typeof obj.spec === 'object') {
    assertNoRemoteDataUrl(obj.spec)
  }
}

function isPlainObject(v: unknown): v is Record<string, unknown> {
  return typeof v === 'object' && v !== null && !Array.isArray(v)
}

function mergeConfig(
  base: Record<string, unknown>,
  override: Record<string, unknown> | undefined,
): Record<string, unknown> {
  if (!override) return base
  const out: Record<string, unknown> = { ...base }
  for (const [k, v] of Object.entries(override)) {
    if (isPlainObject(v) && isPlainObject(out[k])) {
      out[k] = mergeConfig(out[k] as Record<string, unknown>, v)
    } else {
      out[k] = v
    }
  }
  return out
}

export function postProcessChartSvg(svg: string): string {
  // Tag root <svg> as Carrel adaptive chart
  let out = svg.replace(
    /<svg\b([^>]*)>/i,
    (_m, attrs: string) =>
      `<svg${attrs} data-carrel-engine="chart" data-carrel-theme="adaptive">`,
  )

  // Rewrite Carrel hex placeholders into adaptive CSS custom properties
  out = out.replace(/#18181b/gi, 'var(--diag-ink, #18181b)')
  // Vega draws rules and texts without a colour of their own in black.
  out = out.replace(/(fill|stroke)="(?:black|#000|#000000)"/gi, '$1="var(--diag-ink, #18181b)"')
  out = out.replace(/#67676f/gi, 'var(--diag-muted, #67676f)')
  out = out.replace(/#e7e7ea/gi, 'var(--diag-rule, #e7e7ea)')
  out = out.replace(/#d4d4d8/gi, 'var(--diag-rule-strong, #d4d4d8)')
  return out
}

export async function renderChart(
  fig: ChartFigureInput,
  lang: Lang,
  primaryLang: Lang,
): Promise<string> {
  const rawSpec = fig.spec
  if (!isPlainObject(rawSpec)) {
    throw new Error('chart spec must be a JSON object')
  }

  const baseVl = isPlainObject(rawSpec.vl) ? rawSpec.vl : rawSpec
  assertNoRemoteDataUrl(baseVl)

  const carrelConfig: Record<string, unknown> = {
    background: 'transparent',
    font: 'system-ui, -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif',
    view: {
      stroke: 'transparent',
    },
    axis: {
      domainColor: '#d4d4d8',
      domainWidth: 1,
      tickColor: '#d4d4d8',
      tickSize: 4,
      gridColor: '#e7e7ea',
      gridDash: [2, 3],
      labelColor: '#67676f',
      labelFontSize: 11,
      labelLimit: 180,
      labelOverlap: 'parity',
      titleColor: '#18181b',
      titleFontSize: 12,
      titleFontWeight: 600,
      titlePadding: 10,
    },
    legend: {
      labelColor: '#18181b',
      labelFontSize: 11,
      titleColor: '#18181b',
      titleFontSize: 12,
      titleFontWeight: 600,
    },
    title: {
      color: '#18181b',
      subtitleColor: '#67676f',
      fontSize: 14,
      fontWeight: 600,
      offset: 12,
    },
    header: {
      labelColor: '#18181b',
      titleColor: '#18181b',
    },
    range: {
      category: CARREL_CATEGORY_PALETTE,
    },
  }

  const isMultiView =
    'hconcat' in baseVl || 'vconcat' in baseVl || 'concat' in baseVl || 'facet' in baseVl || 'repeat' in baseVl
  const vlSpec: Record<string, unknown> = {
    ...(!isMultiView && baseVl.width == null ? { width: 520 } : {}),
    ...(!isMultiView && baseVl.height == null ? { height: 300 } : {}),
    ...baseVl,
    background: 'transparent',
    config: mergeConfig(carrelConfig, isPlainObject(baseVl.config) ? baseVl.config : undefined),
  }

  if (isPlainObject(vlSpec.title) && ('en' in vlSpec.title || 'fr' in vlSpec.title)) {
    vlSpec.title = resolveText(vlSpec.title as Text, lang, primaryLang).text
  }
  if (vlSpec.title == null && fig.title) {
    const resolvedTitle = resolveText(fig.title, lang, primaryLang).text
    if (resolvedTitle) vlSpec.title = resolvedTitle
  }

  // Lazy-load vega-lite + vega in parallel so initial bundle stays lean.
  const [vl, vega] = await Promise.all([import('vega-lite'), import('vega')])

  const compiled = vl.compile(vlSpec as unknown as Parameters<typeof vl.compile>[0])
  const runtime = vega.parse(compiled.spec)
  const view = new vega.View(runtime, { renderer: 'none' })
  try {
    const svg = await view.toSVG()
    return postProcessChartSvg(svg)
  } finally {
    view.finalize()
  }
}
