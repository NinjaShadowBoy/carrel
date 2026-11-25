import { onBeforeUnmount, ref, type Ref } from 'vue'

export function useMediaQuery(query: string): Ref<boolean> {
  const matches = ref(false)
  let media: MediaQueryList | undefined
  const update = (event?: MediaQueryListEvent) => {
    matches.value = event?.matches ?? media?.matches ?? false
  }

  if (typeof window !== 'undefined' && typeof window.matchMedia === 'function') {
    media = window.matchMedia(query)
    update()
    media.addEventListener('change', update)
    onBeforeUnmount(() => media?.removeEventListener('change', update))
  }
  return matches
}
