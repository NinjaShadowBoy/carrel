import { describe, expect, it } from 'vitest'
import { adaptChemMarkup } from '~/lib/engines/chem'

describe('molecule colours', () => {
  it('leaves the bond mask alone and adapts the rest', () => {
    const mask = '<mask id="m"><rect width="9" height="9" fill="white"></rect><circle r="2" fill="black"></circle></mask>'
    const out = adaptChemMarkup(`<rect width="9" height="9" fill="white"></rect>${mask}<line stroke="#18181b"></line>`)
    expect(out).toBe(`${mask}<line stroke="var(--diag-ink, #18181b)"></line>`)
  })
})
