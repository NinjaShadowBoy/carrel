<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref } from 'vue'
import { useRoute } from 'vue-router'
import { useI18n } from 'vue-i18n'
import Icon from './Icon.vue'

const props = defineProps<{ routing: boolean; onDevice: boolean }>()
const { t } = useI18n()
const route = useRoute()
const sections = computed(() => [
  { id: 'sec-appearance', icon: 'sun' as const, label: t('settings.appearance') },
  { id: 'sec-ai', icon: 'sparkle' as const, label: t('settings.ai') },
  ...(props.routing ? [{ id: 'sec-models', icon: 'modules' as const, label: t('settings.models') }] : []),
  { id: 'sec-jobs', icon: 'jobs' as const, label: t('settings.jobs') },
  ...(!props.onDevice ? [{ id: 'sec-sandbox', icon: 'example' as const, label: t('settings.sandbox.title') }] : []),
  { id: 'sec-tools', icon: 'diagram' as const, label: t('ux.localTools') },
  { id: 'sec-library', icon: 'library' as const, label: t('settings.library') },
  { id: 'sec-app', icon: 'logo' as const, label: t('settings.application') },
])
const sectionId = ref('sec-appearance')
const reversed = computed(() => [...sections.value].reverse())
function trackSection() {
  const marker = Math.max(88, window.innerHeight * .25)
  const atEnd = window.scrollY + window.innerHeight >= document.documentElement.scrollHeight - 2
  const current = reversed.value.find(({ id }) => {
    const el = document.getElementById(id)
    return el && (atEnd || el.getBoundingClientRect().top <= marker)
  })
  sectionId.value = current?.id ?? 'sec-appearance'
}
onMounted(() => {
  window.addEventListener('scroll', trackSection, { passive: true })
  if (route.hash === '#sec-sandbox') void nextTick(() => jumpTo('sec-sandbox'))
  else trackSection()
})
onBeforeUnmount(() => window.removeEventListener('scroll', trackSection))
function jumpTo(id: string) {
  sectionId.value = id
  const section = document.getElementById(id)
  section?.focus({ preventScroll: true })
  section?.scrollIntoView({ behavior: matchMedia('(prefers-reduced-motion: reduce)').matches ? 'instant' : 'smooth' })
}
</script>

<template>
  <nav class="sec-nav" :style="{ '--section-count': sections.length }" :aria-label="$t('settings.title')">
    <button v-for="sec in sections" :key="sec.id" type="button" :aria-controls="sec.id" :aria-current="sec.id === sectionId ? 'location' : undefined" @click="jumpTo(sec.id)">
      <Icon :name="sec.icon" />
      {{ sec.label }}
    </button>
  </nav>
</template>

<style scoped>
.sec-nav {
  display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 148px), 1fr));
  align-content: start; gap: 2px; padding: 6px;
  background: var(--surface); border: 1px solid var(--rule); border-radius: var(--radius-xl); box-shadow: var(--shadow-xs);
}
.sec-nav button {
  display: flex; align-items: center; gap: 10px; text-align: left; padding: 10px;
  border-radius: var(--r-item); color: var(--ink-2); font: 500 var(--fs-sm)/1.35 var(--sans); cursor: pointer;
  transition: background-color var(--t-fast), color var(--t-fast);
}
.sec-nav .ico { flex: none; width: 16px; height: 16px; color: var(--muted); }
.sec-nav button:is(:hover, :focus-visible, [aria-current]) { background: var(--primary-soft); color: var(--primary); }
@container preferences (min-width: 810px) {
  .sec-nav {
    grid-template-columns: 1fr; position: sticky; top: calc(var(--header-h) + 18px); align-self: start;
    grid-row: 1 / span var(--section-count); max-height: calc(100dvh - var(--header-h) - 48px); overflow-y: auto;
  }
}
@media (pointer: coarse) { .sec-nav button { min-height: 44px; } }
</style>
