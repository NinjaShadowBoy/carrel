<script setup lang="ts">
// Renders a course icon spec: a Lucide icon from the boot subset ("database")
// or a sanitised inline SVG ("svg:<svg...>"). Unknown/legacy specs fall back cleanly.
import { computed } from 'vue'
import lucideSubset from 'virtual:lucide-subset'
import { parseCourseIcon, sanitizeCourseSvg } from '../lib/courseIcon'

const subsetNames = new Set<string>([
  ...Object.keys(lucideSubset.icons ?? {}),
  ...Object.keys(lucideSubset.aliases ?? {}),
])

const props = defineProps<{ spec: string }>()

const parsed = computed(() => parseCourseIcon(props.spec))

const iconifyName = computed(() => {
  const p = parsed.value
  if (p.kind !== 'lucide') return ''
  return subsetNames.has(p.name) ? `i-lucide-${p.name}` : 'i-lucide-graduation-cap'
})

const safeSvg = computed(() => (parsed.value.kind === 'svg' ? sanitizeCourseSvg(parsed.value.svg) : ''))
</script>

<template>
  <span v-if="parsed.kind === 'svg'" class="inline-grid place-items-center [&>svg]:size-full" v-html="safeSvg" />
  <UIcon v-else :name="iconifyName" />
</template>
