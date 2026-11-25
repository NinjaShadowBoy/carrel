import { onBeforeUnmount, ref } from 'vue'

/** A ref with Date.now(), refreshed every `ms` while the component lives. */
export function useNow(ms = 1000) {
  const now = ref(Date.now())
  const t = setInterval(() => (now.value = Date.now()), ms)
  onBeforeUnmount(() => clearInterval(t))
  return now
}
