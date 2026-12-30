import type { Lang, Text } from '../../api/types'
import type { DiagramSidecar } from '../diagramSvg'

export type TierBFigure = DiagramSidecar & {
  engine?: string
  title?: Text
  spec?: unknown
}

export function isTierBEngine(engine?: string): boolean {
  return engine === 'chem' || engine === 'chart' || engine === 'geo' || engine === 'wave'
}

export async function renderTierB(
  fig: TierBFigure,
  lang: Lang,
  primaryLang: Lang,
): Promise<string | null> {
  if (fig.engine === 'chem') {
    const { renderChem } = await import('./chem')
    return renderChem(fig, lang, primaryLang)
  }
  if (fig.engine === 'chart') {
    const { renderChart } = await import('./chart')
    return renderChart(fig, lang, primaryLang)
  }
  if (fig.engine === 'geo') {
    const { renderGeo } = await import('./geo')
    return renderGeo(fig, lang, primaryLang)
  }
  if (fig.engine === 'wave') {
    const { renderWave } = await import('./wave')
    return renderWave(fig, lang, primaryLang)
  }
  return null
}
