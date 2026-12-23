/** Data only. No lesson-supplied SVG, styles, formulas or executable code. */
export interface AnatomyModel {
  view?: 'mixer' | 'stacks'
  title: string
  unit: string
  channels: string[]
  steps: { label: string; values: number[]; detail: string }[]
}

export function isAnatomyModel(input: unknown): input is AnatomyModel {
  if (!input || typeof input !== 'object') return false
  const { view, title, unit, channels, steps } = input as Partial<AnatomyModel>
  const text = (s: unknown) => typeof s === 'string' && !!s.trim()
  return (view === undefined || view === 'mixer' || view === 'stacks')
    && text(title) && text(unit)
    && Array.isArray(channels) && channels.length >= 2 && channels.length <= 6 && channels.every(text)
    && Array.isArray(steps) && steps.length >= 2 && steps.length <= 12
    && steps.every(step => step && text(step.label) && text(step.detail)
      && Array.isArray(step.values) && step.values.length === channels.length
      && step.values.every(v => Number.isFinite(v) && v >= 0 && (view !== 'stacks' || (Number.isInteger(v) && v <= 12))))
}
