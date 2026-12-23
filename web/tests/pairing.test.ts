import { describe, expect, it } from 'vitest'
import { pairingCode } from '~/lib/pairing'

describe('phone invite links', () => {
  it.each(['/#/pair?code=ab%32', '/?code=ab2#/pair', '/#/pair?other=x&code=ab2&lang=en'])('reads %s', path => {
    expect(pairingCode('https://example.test' + path)).toBe('ab2')
  })
  it('ignores a missing code', () => {
    expect(pairingCode('/#/pair?other=x')).toBe('')
  })
})
