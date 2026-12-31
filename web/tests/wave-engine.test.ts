import { describe, expect, it } from 'vitest'
import { holdLevels, postProcessWaveSvg } from '~/lib/engines/wave'

describe('timing diagrams', () => {
  it('holds a repeated level instead of drawing a glitch', () => {
    expect(holdLevels([{ name: 'clk', wave: '0110011' }, ['bus', { wave: '33.x' }], {}])).toEqual([
      { name: 'clk', wave: '01.0.1.' },
      ['bus', { wave: '33.x' }],
      {},
    ])
  })

  it('keeps value bands coloured, never black', () => {
    const css = postProcessWaveSvg('<svg><style>.s7{fill:#fff}.s8{fill:#ffffb4}.s6{fill:#000}</style></svg>')
    expect(css).toContain('.s7{fill:var(--diag-surface, #fafafa)}')
    expect(css).toMatch(/\.s8\{fill:color-mix\([^}]*\)\}/)
    expect(css).not.toContain(')fb4')
  })
})
