<script setup lang="ts">
// Renders a Text value (string | {fr, en}) in the course's content language,
// with a small language tag when it falls back to another language.
// `both` shows the two versions, primary first.
import InlineText from './ui/InlineText.vue'
import { computed } from 'vue'
import type { Lang, Text } from '../api/types'
import { bothTexts, resolveText } from '../lib/text'
import { useCourseOptional } from '../stores/course'
import { app } from '../stores/app'

const props = defineProps<{ t: Text | null | undefined; lang?: Lang; both?: boolean; noTag?: boolean; literal?: boolean }>()
const ctx = useCourseOptional()

const primary = computed<Lang>(() => ctx?.primary.value ?? app.info?.settings.ui_lang ?? 'en')
const lang = computed<Lang>(() => props.lang ?? ctx?.lang.value ?? primary.value)
const r = computed(() => resolveText(props.t, lang.value, primary.value))
const pair = computed(() => (props.both ? bothTexts(props.t, primary.value) : []))
const showTag = computed(() => !props.noTag && r.value.fallback && r.value.lang && (ctx?.bilingual.value ?? false))
</script>

<template>
  <template v-if="both && pair.length > 1">
    <span class="tx-both">
      <span v-for="(p, i) in pair" :key="i" :lang="p.lang ?? undefined" :class="{ 'tx-alt': i > 0 }"><InlineText :text="p.text" :literal="literal" /></span>
    </span>
  </template>
  <template v-else>
    <span :lang="r.lang ?? undefined"><InlineText :text="r.text" :literal="literal" /></span><UBadge v-if="showTag" as="abbr" variant="outline" size="sm" class="ms-1 align-middle uppercase tracking-[0.06em] no-underline" :title="r.lang ?? ''">{{ r.lang }}</UBadge>
  </template>
</template>

<style scoped>
.tx-both { display: inline-flex; flex-direction: column; gap: 2px; }
.tx-alt { color: var(--muted); font-style: italic; }
</style>
