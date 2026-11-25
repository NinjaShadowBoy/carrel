<script setup lang="ts">
// Renders any course icon spec: a Lucide icon ("database"), a Simple Icons real
// logo ("si:python"), or a sanitised AI-generated inline SVG ("svg:<svg...>").
// Automatically lazy-loads the full Lucide or Simple Icons collection when needed.
import { computed, watchEffect } from 'vue'
import { parseCourseIcon, sanitizeCourseSvg } from '../lib/courseIcon'
import {
  ensureLucideAll,
  ensureSimpleIcons,
  hasCoreLucide,
  lucideAllFailed,
  lucideAllReady,
  simpleIconsFailed,
  simpleIconsReady,
} from '../lib/iconLoader'

const props = defineProps<{ spec: string }>()

const parsed = computed(() => parseCourseIcon(props.spec))

watchEffect(() => {
  const p = parsed.value
  if (p.kind === 'simple' && !simpleIconsReady.value) {
    void ensureSimpleIcons()
  } else if (p.kind === 'lucide' && !hasCoreLucide(p.name) && !lucideAllReady.value) {
    void ensureLucideAll()
  }
})

const iconifyName = computed(() => {
  const p = parsed.value
  if (p.kind === 'simple') return simpleIconsReady.value ? `i-si-${p.slug}` : ''
  if (p.kind === 'lucide') {
    if (hasCoreLucide(p.name) || lucideAllReady.value) return `i-lucide-${p.name}`
    return ''
  }
  return ''
})

const safeSvg = computed(() => (parsed.value.kind === 'svg' ? sanitizeCourseSvg(parsed.value.svg) : ''))

// A collection that failed to load would otherwise leave the anonymous grey
// square, which reads as a broken icon set rather than a missing logo.
const fallbackName = computed(() => {
  const p = parsed.value
  if (p.kind === 'simple' && simpleIconsFailed.value) return 'i-lucide-tag'
  if (p.kind === 'lucide' && lucideAllFailed.value && !hasCoreLucide(p.name)) return 'i-lucide-tag'
  return ''
})
</script>

<template>
  <span v-if="parsed.kind === 'svg'" class="inline-grid place-items-center [&>svg]:size-full" v-html="safeSvg" />
  <UIcon v-else-if="iconifyName" :name="iconifyName" />
  <UIcon v-else-if="fallbackName" :name="fallbackName" class="opacity-50" />
  <span v-else class="inline-block size-full rounded-[3px] bg-current/15" />
</template>
