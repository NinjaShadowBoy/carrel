import { defineStore } from 'pinia'
import { shallowRef } from 'vue'

export interface CacheEntry<T = unknown> {
  data: T
  at: number
}

export interface SwrOptions {
  /** Freshness window before background revalidation triggers (default: 45s). */
  ttlMs?: number
  /** Bypass TTL and always fetch fresh data (still keeps stale value while loading). */
  force?: boolean
}

const DEFAULT_TTL_MS = 45_000
const MAX_ENTRIES = 160

/**
 * Shared Stale-While-Revalidate (SWR) Pinia cache backed by `shallowRef`.
 * - Zero deep-proxy overhead on large payloads (glossary, exam summary, analytics).
 * - Deduplicates concurrent in-flight requests per key.
 * - `peek(key)` reads cached data synchronously on mount so tabs render in 0ms.
 * - Errors during background revalidation preserve the last good snapshot.
 */
export const useDataCacheStore = defineStore('dataCache', () => {
  const entries = shallowRef<Record<string, CacheEntry>>({})
  const inflight = new Map<string, Promise<unknown>>()
  const epoch = { value: 0 }

  function peek<T>(key: string): T | null {
    const entry = entries.value[key]
    return entry ? (entry.data as T) : null
  }

  function isFresh(key: string, ttlMs = DEFAULT_TTL_MS): boolean {
    const entry = entries.value[key]
    return !!entry && Date.now() - entry.at < ttlMs
  }

  function set<T>(key: string, data: T): void {
    const prev = entries.value
    const next: Record<string, CacheEntry> = { ...prev }
    // Delete first so updated keys move to the end for simple insertion-order LRU eviction.
    if (key in next) delete next[key]
    next[key] = { data, at: Date.now() }
    const keys = Object.keys(next)
    if (keys.length > MAX_ENTRIES) {
      for (const oldKey of keys.slice(0, keys.length - MAX_ENTRIES)) {
        delete next[oldKey]
      }
    }
    entries.value = next
  }

  function invalidate(key: string): void {
    if (!(key in entries.value)) return
    const next = { ...entries.value }
    delete next[key]
    entries.value = next
  }

  function invalidatePrefix(prefix: string): void {
    const prev = entries.value
    let changed = false
    const next: Record<string, CacheEntry> = {}
    for (const [k, v] of Object.entries(prev)) {
      if (k.startsWith(prefix)) {
        changed = true
      } else {
        next[k] = v
      }
    }
    if (changed) entries.value = next
    for (const k of [...inflight.keys()]) {
      if (k.startsWith(prefix)) inflight.delete(k)
    }
    epoch.value++
  }

  function clear(): void {
    entries.value = {}
    inflight.clear()
    epoch.value++
  }

  function revalidate<T>(
    key: string,
    fetcher: () => Promise<T>,
    onUpdate?: (data: T) => void,
  ): Promise<T> {
    const existing = inflight.get(key)
    if (existing) return existing as Promise<T>
    const startEpoch = epoch.value
    const p = fetcher()
      .then((data) => {
        // Ignore stale completions if invalidated or superseded mid-flight.
        if (epoch.value === startEpoch && inflight.get(key) === p) {
          set(key, data)
          onUpdate?.(data)
        }
        return data
      })
      .finally(() => {
        if (inflight.get(key) === p) inflight.delete(key)
      })
    inflight.set(key, p)
    return p
  }

  /**
   * Returns cached data immediately when available and refreshes silently in
   * the background if stale. Throws only when no cached value exists and the
   * fetch fails (so UI preserves stale content on transient errors).
   */
  async function swr<T>(
    key: string,
    fetcher: () => Promise<T>,
    opts: SwrOptions = {},
    onUpdate?: (data: T) => void,
  ): Promise<T> {
    const ttlMs = opts.ttlMs ?? DEFAULT_TTL_MS
    const cached = entries.value[key]
    if (cached && !opts.force) {
      if (Date.now() - cached.at >= ttlMs) {
        void revalidate(key, fetcher, onUpdate).catch(() => {
          // Keep stale data on background refresh error.
        })
      }
      return cached.data as T
    }
    if (cached && opts.force) {
      return revalidate(key, fetcher, onUpdate)
    }
    return revalidate(key, fetcher, onUpdate)
  }

  /**
   * Optimistically mutates a cached entry immediately, then commits to the
   * server. Rolls back to the previous cached value if `commit` rejects.
   */
  async function optimistic<T, R = T>(
    key: string,
    updater: (prev: T) => T,
    commit: () => Promise<R>,
    onResult?: (res: R) => T,
  ): Promise<R> {
    const prevEntry = entries.value[key]
    if (prevEntry) {
      set(key, updater(prevEntry.data as T))
    }
    try {
      const res = await commit()
      if (onResult) set(key, onResult(res))
      return res
    } catch (e) {
      if (prevEntry) {
        set(key, prevEntry.data)
      } else {
        invalidate(key)
      }
      throw e
    }
  }

  return {
    entries,
    peek,
    isFresh,
    set,
    invalidate,
    invalidatePrefix,
    clear,
    swr,
    optimistic,
  }
})
