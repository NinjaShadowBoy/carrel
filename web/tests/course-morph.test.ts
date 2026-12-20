import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import {
  captureCourseMorph,
  consumeMorphSnapshot,
  playCourseMorph,
} from '../app/composables/useCourseMorph'

function makeRect(left: number, top: number, width: number, height: number): DOMRect {
  return {
    left,
    top,
    width,
    height,
    right: left + width,
    bottom: top + height,
    x: left,
    y: top,
    toJSON: () => ({}),
  } as DOMRect
}

describe('useCourseMorph (non-blocking FLIP)', () => {
  beforeEach(() => {
    document.body.innerHTML = ''
    vi.stubGlobal('matchMedia', (q: string) => ({
      matches: false,
      media: q,
      addEventListener: () => {},
      removeEventListener: () => {},
    }))
    vi.stubGlobal('requestAnimationFrame', (cb: FrameRequestCallback) => {
      cb(0)
      return 1
    })
  })

  afterEach(() => {
    consumeMorphSnapshot('gdge')
    vi.unstubAllGlobals()
  })

  it('captures and consumes a course snapshot for matching course id only', () => {
    const card = document.createElement('div')
    card.dataset.morphShell = 'gdge'
    card.getBoundingClientRect = () => makeRect(20, 40, 300, 180)
    document.body.appendChild(card)

    captureCourseMorph('gdge', 'enter')
    expect(consumeMorphSnapshot('other')).toBeNull()

    captureCourseMorph('gdge', 'enter')
    const snap = consumeMorphSnapshot('gdge')
    expect(snap).not.toBeNull()
    expect(snap?.direction).toBe('enter')
    expect(snap?.shell).toEqual({ left: 20, top: 40, width: 300, height: 180 })
  })

  it('skips capture when prefers-reduced-motion is enabled', () => {
    vi.stubGlobal('matchMedia', (q: string) => ({
      matches: true,
      media: q,
      addEventListener: () => {},
      removeEventListener: () => {},
    }))
    const card = document.createElement('div')
    card.dataset.morphShell = 'gdge'
    card.getBoundingClientRect = () => makeRect(20, 40, 300, 180)
    document.body.appendChild(card)

    captureCourseMorph('gdge', 'enter')
    expect(consumeMorphSnapshot('gdge')).toBeNull()
  })

  it('never throws if destination elements lack Web Animations API', () => {
    const card = document.createElement('div')
    card.dataset.morphShell = 'gdge'
    card.getBoundingClientRect = () => makeRect(20, 40, 300, 180)
    document.body.appendChild(card)

    captureCourseMorph('gdge', 'enter')
    document.body.innerHTML = ''
    const head = document.createElement('header')
    head.dataset.morphShell = 'gdge'
    head.getBoundingClientRect = () => makeRect(0, 52, 900, 120)
    document.body.appendChild(head)

    expect(() => playCourseMorph('gdge')).not.toThrow()
    // Ghost clone is cleaned up synchronously when Element.animate is absent.
    expect(document.body.querySelector('[aria-hidden="true"]')).toBeNull()
  })
})
