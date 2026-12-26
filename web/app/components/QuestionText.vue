<script setup lang="ts">
// Render block Markdown without mounting interactive lesson fences inside questions.
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import type { Lang, Text } from '../api/types'
import { bothTexts, resolveText } from '../lib/text'
import { renderCarrel } from '../lib/markdown'
import { useCourseOptional } from '../stores/course'

const props = defineProps<{ t?: Text; lang?: Lang; both?: boolean; noTag?: boolean; course?: string; links?: boolean }>()
const ctx = useCourseOptional()
const { t, locale } = useI18n()
const content = computed(() => {
  const primary = ctx?.primary.value ?? (locale.value === 'fr' ? 'fr' : 'en')
  const lang = props.lang ?? ctx?.lang.value ?? primary
  const pair = props.both ? bothTexts(props.t, primary) : []
  const parts = pair.length > 1
    ? pair.map(p => ({ ...p, fallback: false }))
    : [resolveText(props.t, lang, primary)]
  return parts.map(part => ({
    lang: typeof props.t === 'string' && !ctx ? undefined : part.lang ?? undefined,
    tag: !props.noTag && part.fallback && ctx?.bilingual.value,
    html: renderCarrel(typeof part.text === 'string' ? part.text : '', {
      course: props.course ?? ctx?.id.value ?? '',
      question: true,
      allowSources: props.links,
      alertLabel: a => t(`alert.${a}`),
    }).html,
  }))
})
</script>

<template>
  <div class="study-text prose">
    <div v-for="(part, i) in content" :key="i" :lang="part.lang" class="version">
      <UBadge v-if="part.tag" size="xs" variant="outline" class="float-end ms-1 uppercase">{{ part.lang }}</UBadge>
      <div v-html="part.html" />
    </div>
  </div>
</template>

<style scoped>
.study-text.prose { font: inherit; letter-spacing: inherit; color: inherit; white-space: normal; min-width: 0; overflow-wrap: anywhere; }
.version + .version { margin-top: .5em; padding-top: .5em; border-top: 1px solid var(--rule); color: var(--ink-2); }
.version > div :deep(:first-child) { margin-top: 0; }
.version > div :deep(:last-child) { margin-bottom: 0; }
.version :deep(p + p) { margin-top: .6em; }
.version :deep(p) { white-space: pre-line; }
.version :deep(.code-block), .version :deep(.table-wrap) { margin-block: .7em; max-width: 100%; }
.version :deep(.cb-head) { height: 28px; }
@media print {
  .version :deep(pre) { white-space: pre-wrap; overflow-wrap: anywhere; }
  .version :deep(.table-wrap) { overflow: visible; }
}
</style>
