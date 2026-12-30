<script lang="ts">
// The frame page is large, so every diagram on every lesson shares one download.
let frame: Promise<string> | null = null
function loadFrame(): Promise<string> {
  frame ??= fetch(new URL('alera/frame.html', document.baseURI))
    .then(async (response) => {
      if (!response.ok) throw new Error(`HTTP ${response.status}`)
      return response.text()
    })
    .catch((error) => {
      frame = null
      throw error
    })
  return frame
}
</script>

<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useAppStore } from '../../stores/app'

const props = defineProps<{ source: string }>()
const app = useAppStore()
const figure = ref<HTMLElement>()
const view = ref<HTMLIFrameElement>()
const page = ref('')
const error = ref('')
let ready = false
let observer: IntersectionObserver | null = null

function draw() {
  if (!ready) return
  error.value = ''
  // The sandboxed frame has no origin to name, and the source is lesson text.
  view.value?.contentWindow?.postMessage({ type: 'alera:draw', source: props.source, dark: app.dark }, '*')
}

function onMessage(event: MessageEvent) {
  if (!view.value || event.source !== view.value.contentWindow) return
  if (event.data?.type === 'alera:ready') {
    ready = true
    draw()
  } else if (event.data?.type === 'alera:error') {
    error.value = String(event.data.message)
  }
}

async function load() {
  observer?.disconnect()
  try {
    page.value = await loadFrame()
  } catch (e) {
    error.value = e instanceof Error ? e.message : String(e)
  }
}

onMounted(() => {
  window.addEventListener('message', onMessage)
  // Each diagram holds a WebGL context, so wait until the reader gets close.
  if (typeof IntersectionObserver === 'undefined' || !figure.value) return void load()
  observer = new IntersectionObserver((entries) => {
    if (entries.some(entry => entry.isIntersecting)) void load()
  }, { rootMargin: '400px' })
  observer.observe(figure.value)
})
onBeforeUnmount(() => {
  window.removeEventListener('message', onMessage)
  observer?.disconnect()
})
watch([() => props.source, () => app.dark], draw)
</script>

<template>
  <figure ref="figure" class="alera no-anchor">
    <iframe
      v-if="page"
      ref="view"
      :srcdoc="page"
      :title="$t('alera.title')"
      sandbox="allow-scripts allow-downloads allow-popups allow-popups-to-escape-sandbox"
      allowfullscreen
    />
    <p v-if="error" role="alert" class="failed">{{ $t('alera.failed', { message: error }) }}</p>
    <figcaption>
      <details :open="!!error">
        <summary>{{ $t('alera.source') }}</summary>
        <pre><code>{{ source }}</code></pre>
      </details>
      <UButton v-if="page" size="sm" color="neutral" variant="ghost" icon="i-lucide-maximize" @click="view?.requestFullscreen?.()">
        {{ $t('alera.full') }}
      </UButton>
    </figcaption>
  </figure>
</template>

<style scoped>
.alera { margin: 1.5rem 0; border: 1px solid var(--line); border-radius: 12px; overflow: hidden; background: var(--surface); }
.alera iframe { display: block; width: 100%; aspect-ratio: 16 / 10; min-height: 320px; border: 0; }
.alera figcaption { display: flex; align-items: flex-start; justify-content: space-between; gap: .75rem; padding: .5rem .75rem; font-size: .875rem; }
.alera details { min-width: 0; flex: 1; }
.alera summary { cursor: pointer; padding: .25rem 0; }
.alera pre { overflow-x: auto; }
.failed { margin: 0; padding: .75rem; color: var(--ink); }
</style>
