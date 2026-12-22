// @vitest-environment node
import { describe, expect, it } from 'vitest'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { includeSource, selection, stripSlices } from '../scripts/slices'

describe('optional builds', () => {
  it('keeps stable bits and rejects invalid requests', () => {
    expect(selection('none')).toEqual({ names: [], hex: '0x0000' })
    expect(selection('rewards,assistant')).toEqual(selection('0x0021'))
    expect(selection().hex).toBe('0x01ff')
    expect(() => selection('0x200')).toThrow()
    expect(() => selection('unknown')).toThrow()
    expect(() => stripSlices('// #slice assistant\n// #end analytics', [], 'x')).toThrow()
    expect(() => stripSlices('// #slice rewards', [], 'x')).toThrow()
  })

  it('keeps the API and lesson dependencies independent for every mask', () => {
    const read = (file: string) => readFileSync(resolve(import.meta.dirname, '../app', file), 'utf8')
    const client = read('api/client.ts')
    const lesson = read('pages/c/[id]/lessons/[lid].vue')
    const markers = {
      assistant: 'chat/turn', analytics: 'get<AnalyticsReport>', notebook: 'export/notebook',
      packages: 'imports/pending', changelog: 'changelog', rewards: 'study-days', quotas: 'providers/quotas',
    }
    for (let mask = 0; mask <= Number(selection().hex); mask++) {
      const { names, hex } = selection('0x' + mask.toString(16))
      expect(includeSource('components/lesson/AnatomyFigure.vue', names)).toBe(names.includes('anatomy'))
      expect(includeSource('components/lesson/AnatomyTable.vue', names)).toBe(true)
      expect(includeSource('stores/chat.ts', names)).toBe(names.includes('assistant'))
      const api = stripSlices(client, names, hex)
      for (const [feature, marker] of Object.entries(markers)) {
        expect(api.includes(marker), hex + ' ' + feature).toBe(names.includes(feature))
      }
      const page = stripSlices(lesson, names, hex)
      expect(page.includes('lib/rewards/audio'), hex).toBe(names.includes('rewards'))
      expect(page.includes('PracticeRound'), hex).toBe(names.includes('rounds'))
      expect(page.includes('exportUrl'), hex).toBe(names.includes('packages'))
    }
  })
})
