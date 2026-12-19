<script setup lang="ts">
import DOMPurify from 'dompurify'
import { computed, useId } from 'vue'

// Vector marks are inlined (currentColor-aware); a few brands only publish a
// raster mark, so PNGs are imported as URLs and rendered as <img>.
const SVGS = import.meta.glob<string>('../assets/providers/*.svg', { query: '?raw', import: 'default', eager: true })
const RASTERS = import.meta.glob<string>('../assets/providers/*.png', { query: '?url', import: 'default', eager: true })
const byId: Record<string, string> = {}
for (const [path, svg] of Object.entries(SVGS)) byId[path.slice(path.lastIndexOf('/') + 1, -4)] = svg
const pngById: Record<string, string> = {}
for (const [path, url] of Object.entries(RASTERS)) pngById[path.slice(path.lastIndexOf('/') + 1, -4)] = url

const props = withDefaults(defineProps<{ provider?: string; size?: number }>(), { provider: '', size: 16 })

const uid = useId()
const safeSvg = computed(() => {
  const raw = byId[props.provider]
  if (!raw) return ''
  const scoped = raw
    .replace(/id="([^"]+)"/g, `id="$1-${uid}"`)
    .replace(/url\(#([^)]+)\)/g, `url(#$1-${uid})`)
  return DOMPurify.sanitize(scoped, { USE_PROFILES: { svg: true, svgFilters: true } })
})
const raster = computed(() => pngById[props.provider] ?? '')
const fallbackIcon = computed(() =>
  props.provider === 'http'
    ? 'i-lucide-globe'
    : props.provider === 'antigravity'
      ? 'i-lucide-orbit'
      : 'i-lucide-bot',
)
</script>

<template>
  <span v-if="safeSvg" class="prov-ico" :style="{ width: `${size}px`, height: `${size}px` }" aria-hidden="true" v-html="safeSvg" />
  <img v-else-if="raster" class="prov-ico raster" :src="raster" :style="{ width: `${size}px`, height: `${size}px` }" alt="" aria-hidden="true" />
  <UIcon v-else :name="fallbackIcon" class="prov-ico" :style="{ width: `${size}px`, height: `${size}px` }" aria-hidden="true" />
</template>

<style scoped>
.prov-ico { display: inline-flex; flex: none; align-items: center; justify-content: center; vertical-align: middle; }
.prov-ico :deep(svg) { display: block; width: 100%; height: 100%; fill: currentColor; }
.prov-ico.raster { object-fit: contain; border-radius: 3px; }
</style>
