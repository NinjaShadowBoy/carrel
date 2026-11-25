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
export const lucideAllNames = shallowRef<string[]>([])
export const simpleIconNames = shallowRef<string[]>([])

let lucidePromise: Promise<void> | null = null
let simplePromise: Promise<void> | null = null

export function hasCoreLucide(name: string): boolean {
  return subsetNames.has(name)
}

async function fetchCollection(url: string): Promise<IconifyJSON> {
  const res = await fetch(url)
  if (!res.ok) throw new Error(`Failed to load icon collection (${res.status})`)
  return (await res.json()) as IconifyJSON
}

export function ensureLucideAll(): Promise<void> {
  if (lucideAllReady.value) return Promise.resolve()
  if (!lucidePromise) {
    lucidePromise = fetchCollection(lucideAllUrl).then((col) => {
      addCollection(col)
      lucideAllNames.value = Object.keys(col.icons ?? {}).sort()
      lucideAllReady.value = true
    })
  }
  return lucidePromise
}

export function ensureSimpleIcons(): Promise<void> {
  if (simpleIconsReady.value) return Promise.resolve()
  if (!simplePromise) {
    simplePromise = fetchCollection(simpleIconsUrl).then((col) => {
      addCollection(col)
      simpleIconNames.value = Object.keys(col.icons ?? {}).sort()
      simpleIconsReady.value = true
    })
  }
  return simplePromise
}
