declare module 'virtual:lucide-subset' {
  import type { IconifyJSON } from '@iconify/vue'
  const collection: IconifyJSON
  export default collection
}

declare module 'wavedrom' {
  export function renderAny(index: number, source: Record<string, unknown>, waveSkin: unknown): unknown
  export const waveSkin: unknown
  export const onml: {
    stringify: (tree: unknown) => string
  }
  const wavedrom: {
    renderAny: typeof renderAny
    waveSkin: typeof waveSkin
    onml: typeof onml
  }
  export default wavedrom
}
