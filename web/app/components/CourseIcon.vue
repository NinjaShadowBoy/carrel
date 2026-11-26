<script setup lang="ts">
// A course's mark: its icon, real logo, or generated SVG on the accent in scope
// (the course colour). Size in px.
import { computed } from 'vue'
import { resolvedCourseIcon } from '../lib/courseIcon'
import IconGlyph from './IconGlyph.vue'

const props = withDefaults(defineProps<{ course: { icon?: string; title: string; short?: string }; size?: number }>(), { size: 40 })
const spec = computed(() => resolvedCourseIcon(props.course))
const glyphPx = computed(() => Math.round(props.size * 0.52) + 'px')
</script>

<template>
  <span
    class="course-mark inline-grid shrink-0 place-items-center bg-(--primary) text-(--primary-ink)"
    :style="{ width: size + 'px', height: size + 'px', borderRadius: Math.round(size * 0.25) + 'px' }"
    aria-hidden="true"
  >
    <IconGlyph :spec="spec" :style="{ width: glyphPx, height: glyphPx }" />
  </span>
</template>

<style scoped>
.course-mark {
  box-shadow: inset 0 1px 0 rgb(255 255 255 / 20%), 0 1px 2px rgb(0 0 0 / 10%);
}
</style>
