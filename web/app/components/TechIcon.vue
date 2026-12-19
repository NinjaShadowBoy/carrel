<script setup lang="ts">
// Official technology/language SVG icons (Python, Rust, C, Java, Elixir, SQL).
// All SVGs are DOMPurify-sanitized with scoped IDs, matching ProviderIcon.vue.
import DOMPurify from 'dompurify'
import { computed, useId } from 'vue'

const SVGS = import.meta.glob<string>('../assets/tech/*.svg', { query: '?raw', import: 'default', eager: true })
const byId: Record<string, string> = {}
for (const [path, svg] of Object.entries(SVGS)) byId[path.slice(path.lastIndexOf('/') + 1, -4)] = svg

const props = withDefaults(defineProps<{ tech?: string; size?: number }>(), { tech: '', size: 16 })

const uid = useId()
const safeSvg = computed(() => {
  const raw = byId[props.tech]
  if (!raw) return ''
  const scoped = raw
    .replace(/id="([^"]+)"/g, `id="$1-${uid}"`)
    .replace(/url\(#([^)]+)\)/g, `url(#$1-${uid})`)
  return DOMPurify.sanitize(scoped, { USE_PROFILES: { svg: true, svgFilters: true } })
})
</script>

<template>
  <!-- eslint-disable-next-line vue/no-v-html -- sanitized with DOMPurify -->
  <span v-if="safeSvg" class="tech-ico" :style="{ width: `${size}px`, height: `${size}px` }" aria-hidden="true" v-html="safeSvg" />
  <UIcon v-else name="i-lucide-code-2" class="tech-ico" :style="{ width: `${size}px`, height: `${size}px` }" aria-hidden="true" />
</template>

<style scoped>
.tech-ico { display: inline-flex; flex: none; align-items: center; justify-content: center; vertical-align: middle; }
.tech-ico :deep(svg) { display: block; width: 100%; height: 100%; }
</style>
