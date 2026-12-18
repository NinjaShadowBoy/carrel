<script setup lang="ts">
// "What's new": the changelog embedded in Carrel. It opens once after an
// update (settings.seen_version differs from the running version) and from
// Settings. A first run only records the version: a new learner has no
// "before" to compare with.
import { computed, defineAsyncComponent, ref, watch } from 'vue'
import {
  Timeline,
  TimelineConnector,
  TimelineDescription,
  TimelineItem,
  TimelineMarker,
  TimelineTitle,
} from '@ui-sdk/vue/timeline'
import { api } from '../api/client'
import { app, onDevice, saveSettings } from '../stores/app'
import { whatsNewOpen } from '../stores/whatsnew'

const CarrelMarkdown = defineAsyncComponent(() => import('./CarrelMarkdown.vue'))

const md = ref('')
const loading = ref(false)
const loadError = ref<string | null>(null)
const open = computed({ get: () => whatsNewOpen.value, set: (v: boolean) => (whatsNewOpen.value = v) })

interface ReleaseEntry {
  id: string
  title: string
  body: string
}

const releases = computed<ReleaseEntry[]>(() => {
  const src = md.value.trim()
  if (!src.startsWith('## ')) return []
  return src
    .split(/\n(?=## )/)
    .map((chunk, idx) => {
      const nl = chunk.indexOf('\n')
      const heading = (nl >= 0 ? chunk.slice(0, nl) : chunk).replace(/^##\s+/, '').trim()
      const body = nl >= 0 ? chunk.slice(nl + 1).trim() : ''
      return { id: `${idx}-${heading}`, title: heading, body }
    })
    .filter((r) => r.title)
})

watch(
  () => app.info,
  (info) => {
    if (!info || onDevice() || !info.version || info.settings.seen_version === info.version) return
    if (!info.settings.seen_version && !info.library) void markSeen()
    else whatsNewOpen.value = true
  },
  { immediate: true },
)
watch(
  open,
  async (o) => {
    if (o && !md.value) {
      loading.value = true
      loadError.value = null
      try {
        // The dialog title already says what this is: drop the file's own
        // "# Changelog" heading and intro, start at the first version.
        const m = (await api.changelog()).markdown
        const i = m.indexOf('\n## ')
        md.value = i >= 0 ? m.slice(i + 1) : m
      } catch (e) {
        md.value = ''
        loadError.value = e instanceof Error ? e.message : String(e)
      } finally {
        loading.value = false
      }
    }
    if (!o) void markSeen()
  },
  { immediate: true },
)
async function markSeen() {
  const v = app.info?.version
  if (!v || onDevice() || app.info?.settings.seen_version === v) return
  try {
    await saveSettings({ seen_version: v })
  } catch {
    /* shown again next time */
  }
}
</script>

<template>
  <UModal
    v-model:open="open"
    :title="$t('whatsNew.title', { version: (app.info?.version ?? '').replace(/-/g, '‑') })"
    :ui="{ content: 'max-w-2xl max-h-[80vh]', body: 'overflow-y-auto', title: 'pe-8' }"
  >
    <template #body>
      <UAlert
        v-if="loadError"
        color="error"
        icon="i-lucide-circle-alert"
        role="alert"
        :title="$t('whatsNew.loadFailed')"
        :description="loadError"
      />
      <div v-else-if="loading || !md" class="space-y-2.5 py-2" aria-busy="true">
        <USkeleton class="h-5 w-1/3" />
        <USkeleton class="h-4 w-full" />
        <USkeleton class="h-4 w-5/6" />
      </div>
      <Timeline
        v-else-if="releases.length"
        :aria-label="$t('whatsNew.link')"
        class="wn-timeline min-h-0"
      >
        <TimelineItem
          v-for="(rel, i) in releases"
          :key="rel.id"
          :value="rel.id"
          :status="i === 0 ? 'current' : 'complete'"
          class="wn-item"
        >
          <TimelineMarker class="wn-marker" />
          <TimelineConnector class="wn-connector" />
          <TimelineTitle class="wn-title">
            <template #render="{ props }">
              <h3 v-bind="props">{{ rel.title }}</h3>
            </template>
          </TimelineTitle>
          <TimelineDescription v-if="rel.body" class="wn-desc">
            <CarrelMarkdown :source="rel.body" course="" compact />
          </TimelineDescription>
        </TimelineItem>
      </Timeline>
      <div v-else class="min-h-0"><CarrelMarkdown :source="md" course="" compact /></div>
    </template>
  </UModal>
</template>

<style scoped>
.wn-timeline { display: grid; gap: 4px; }
.wn-item {
  position: relative;
  display: grid;
  grid-template-columns: 18px minmax(0, 1fr);
  column-gap: 12px;
  padding-bottom: 18px;
  outline: none;
}
.wn-item:focus-visible { outline: 2px solid var(--primary); outline-offset: 4px; border-radius: 6px; }
.wn-item[data-last], .wn-item:last-child { padding-bottom: 4px; }
.wn-marker {
  grid-column: 1;
  grid-row: 1;
  align-self: center;
  justify-self: center;
  width: 9px;
  height: 9px;
  border-radius: 999px;
  background: var(--rule-strong);
  border: 2px solid var(--surface);
  box-shadow: 0 0 0 1px var(--rule-strong);
  z-index: 1;
}
.wn-item[data-current] .wn-marker {
  background: var(--primary);
  box-shadow: 0 0 0 2px var(--primary-soft);
}
.wn-connector {
  position: absolute;
  left: 8px;
  top: 16px;
  bottom: 0;
  width: 1px;
  background: var(--rule);
}
.wn-item[data-last] .wn-connector,
.wn-item:last-child .wn-connector { display: none; }
.wn-title {
  grid-column: 2;
  grid-row: 1;
  margin: 0 0 6px;
  font: 600 0.95rem/1.35 var(--sans);
  color: var(--ink);
}
.wn-desc {
  grid-column: 2;
  grid-row: 2;
  min-width: 0;
}
</style>
