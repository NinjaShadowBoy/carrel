<script setup lang="ts">
import { computed } from 'vue'
import { renderInline } from '~/lib/markdown'
const props = defineProps<{ text: string }>()
const html = computed(() => renderInline(props.text, '', false))
</script>

<template>
  <span class="notice-text" v-html="html" />
</template>

<style scoped>
.notice-text { overflow-wrap: anywhere; white-space: pre-line; }
.notice-text :deep(code) { font: .9em var(--mono); background: var(--surface-2); padding: .08em .25em; border-radius: 4px; }
.notice-text :deep(a) { color: var(--primary); text-decoration: underline; }
</style>
