import { describe, expect, it } from 'vitest'
import { postProcessChartSvg } from '~/lib/engines/chart'

describe('chart colours', () => {
  it('draws unstyled rules in the ink colour, so they show in dark mode', () => {
    expect(postProcessChartSvg('<svg><line stroke="black"/></svg>')).toContain('stroke="var(--diag-ink, #18181b)"')
  })
})
