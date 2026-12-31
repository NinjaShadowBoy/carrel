import { describe, expect, it } from 'vitest'
import { adaptChemMarkup, drawFormula } from '~/lib/engines/chem'

describe('small molecules', () => {
  it('writes water as a chemist does', () => {
    const text = drawFormula('H2O').inner.replace(/<[^>]*>/g, '')
    expect(text).toBe('H2O')
  })
})

describe('molecule colours', () => {
  it('follows dark mode in bonds that fade between two atoms and in small digits', () => {
    expect(adaptChemMarkup('<stop stop-color="#18181b"></stop>')).toBe('<stop stop-color="var(--diag-ink, #18181b)"></stop>')
    expect(drawFormula('H2O').inner).not.toMatch(/<tspan(?![^>]*fill=)/)
  })

  it('leaves the bond mask alone and adapts the rest', () => {
    const mask = '<mask id="m"><rect width="9" height="9" fill="white"></rect><circle r="2" fill="black"></circle></mask>'
    const out = adaptChemMarkup(`<rect width="9" height="9" fill="white"></rect>${mask}<line stroke="#18181b"></line>`)
    expect(out).toBe(`${mask}<line stroke="var(--diag-ink, #18181b)"></line>`)
  })
})
