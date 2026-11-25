<script setup lang="ts">
// Lucide line icons behind one name -> component map, so views ask for a
// role ("ask", "lesson") and the set can change in one place. Decorative by
// default (aria-hidden); give the surrounding button an aria-label.
import type { PropType } from 'vue'
import { ICONS, type IconName } from './icons'
const props = defineProps({
  name: { type: String as PropType<IconName>, required: true },
  title: { type: String, default: undefined },
})
</script>

<template>
  <component
    :is="ICONS[props.name]"
    class="ico"
    :stroke-width="1.75"
    :aria-hidden="props.title ? undefined : 'true'"
    :aria-label="props.title"
    :role="props.title ? 'img' : undefined"
  />
</template>
