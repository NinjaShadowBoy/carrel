import { createPinia, setActivePinia } from 'pinia'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { useDataCacheStore } from '../app/stores/cache'

describe('useDataCacheStore (SWR Pinia cache)', () => {
  beforeEach(() => {
    setActivePinia(createPinia())
  })

  it('returns cached data synchronously via peek and swr while fresh', async () => {
    const cache = useDataCacheStore()
    const fetcher = vi.fn(async () => ({ count: 42 }))

    const first = await cache.swr('course:gdge:examSummary', fetcher, { ttlMs: 60_000 })
    expect(first).toEqual({ count: 42 })
    expect(cache.peek('course:gdge:examSummary')).toEqual({ count: 42 })

    const second = await cache.swr('course:gdge:examSummary', fetcher, { ttlMs: 60_000 })
    expect(second).toEqual({ count: 42 })
    expect(fetcher).toHaveBeenCalledTimes(1)
  })

  it('deduplicates concurrent in-flight requests for the same key', async () => {
    const cache = useDataCacheStore()
    let resolveFn!: (v: number) => void
    const fetcher = vi.fn(
      () =>
        new Promise<number>((resolve) => {
          resolveFn = resolve
        }),
    )

    const p1 = cache.swr('analytics:usage:default', fetcher)
    const p2 = cache.swr('analytics:usage:default', fetcher)
    resolveFn(99)

    expect(await Promise.all([p1, p2])).toEqual([99, 99])
    expect(fetcher).toHaveBeenCalledTimes(1)
  })

  it('serves stale data immediately and revalidates in the background when TTL expires', async () => {
    const cache = useDataCacheStore()
    cache.set('course:ar:glossary', { v: 1 })
    // Age the entry past TTL.
    cache.entries = {
      ...cache.entries,
      'course:ar:glossary': { data: { v: 1 }, at: Date.now() - 10_000 },
    }

    let updated: { v: number } | null = null
    const fetcher = vi.fn(async () => ({ v: 2 }))
    const immediate = await cache.swr(
      'course:ar:glossary',
      fetcher,
      { ttlMs: 1_000 },
      (next) => {
        updated = next
      },
    )
    expect(immediate).toEqual({ v: 1 })
    await Promise.resolve()
    await Promise.resolve()
    expect(fetcher).toHaveBeenCalledTimes(1)
    expect(updated).toEqual({ v: 2 })
    expect(cache.peek('course:ar:glossary')).toEqual({ v: 2 })
  })

  it('invalidates only matching prefixes without clearing unrelated keys', () => {
    const cache = useDataCacheStore()
    cache.set('course:gdge:glossary', [1])
    cache.set('course:gdge:records', [2])
    cache.set('course:ar:glossary', [3])

    cache.invalidatePrefix('course:gdge:')
    expect(cache.peek('course:gdge:glossary')).toBeNull()
    expect(cache.peek('course:gdge:records')).toBeNull()
    expect(cache.peek('course:ar:glossary')).toEqual([3])
  })

  it('applies optimistic updates immediately and rolls back on failure', async () => {
    const cache = useDataCacheStore()
    cache.set('course:gdge:resources', { markdown: 'old' })

    await expect(
      cache.optimistic(
        'course:gdge:resources',
        (prev: { markdown: string }) => ({ markdown: prev.markdown + ' + draft' }),
        async () => {
          expect(cache.peek('course:gdge:resources')).toEqual({ markdown: 'old + draft' })
          throw new Error('network error')
        },
      ),
    ).rejects.toThrow('network error')

    expect(cache.peek('course:gdge:resources')).toEqual({ markdown: 'old' })
  })
})
