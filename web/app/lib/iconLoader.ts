// Lazy-loaded full icon collections (all 2,100+ Lucide icons and 3,500+ Simple
// Icons brand/tech logos). Loaded on demand when opening the icon picker or
// rendering a course that uses an icon outside the boot subset.
import { ref, shallowRef } from 'vue'
import { addCollection, type IconifyJSON } from '@iconify/vue'
import lucideSubset from 'virtual:lucide-subset'
import lucideAllUrl from 'virtual:lucide-all-url'
import simpleIconsUrl from 'virtual:simple-icons-url'

const subsetNames = new Set<string>([
  ...Object.keys(lucideSubset.icons ?? {}),
  ...Object.keys(lucideSubset.aliases ?? {}),
])

export const lucideAllReady = ref(false)
export const simpleIconsReady = ref(false)
// A collection that cannot load stays unavailable for the session: the SPA
// fallback answers a missing asset with index.html, which parses as neither
// JSON nor icons, so retrying on every icon would refetch the same wrong body.
export const lucideAllFailed = ref(false)
export const simpleIconsFailed = ref(false)
export const lucideAllNames = shallowRef<string[]>([])
export const simpleIconNames = shallowRef<string[]>([])

let lucidePromise: Promise<void> | null = null
let simplePromise: Promise<void> | null = null

export function hasCoreLucide(name: string): boolean {
  return subsetNames.has(name)
}

async function fetchCollection(url: string): Promise<IconifyJSON> {
  const res = await fetch(url)
  if (!res.ok) throw new Error(`failed to load icon collection (${res.status})`)
  const body = await res.text()
  let collection: IconifyJSON
  try {
    collection = JSON.parse(body) as IconifyJSON
  } catch {
    throw new Error(`${url} served ${res.headers.get('content-type') ?? 'unknown'}, not JSON`)
  }
  if (!collection.icons) throw new Error(`${url} is not an icon collection`)
  return collection
}

export function ensureLucideAll(): Promise<void> {
  if (lucideAllReady.value || lucideAllFailed.value) return Promise.resolve()
  if (!lucidePromise) {
    lucidePromise = fetchCollection(lucideAllUrl)
      .then((col) => {
        addCollection(col)
        lucideAllNames.value = Object.keys(col.icons ?? {}).sort()
        lucideAllReady.value = true
      })
      .catch((error: unknown) => {
        lucideAllFailed.value = true
        console.warn(`lucide icons unavailable: ${describe(error)}`)
      })
  }
  return lucidePromise
}

export function ensureSimpleIcons(): Promise<void> {
  if (simpleIconsReady.value || simpleIconsFailed.value) return Promise.resolve()
  if (!simplePromise) {
    simplePromise = fetchCollection(simpleIconsUrl)
      .then((col) => {
        addCollection(col)
        simpleIconNames.value = Object.keys(col.icons ?? {}).sort()
        simpleIconsReady.value = true
      })
      .catch((error: unknown) => {
        simpleIconsFailed.value = true
        console.warn(`brand logos unavailable: ${describe(error)}`)
      })
  }
  return simplePromise
}

function describe(error: unknown): string {
  return error instanceof Error ? error.message : String(error)
}
