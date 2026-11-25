<script setup lang="ts">
// "What's new": the changelog embedded in Carrel. It opens once after an
// update (settings.seen_version differs from the running version) and from
// Settings. A first run only records the version: a new learner has no
// "before" to compare with.
import { computed, defineAsyncComponent, ref, watch } from 'vue'
import { api } from '../api/client'
import { app, onDevice, saveSettings } from '../stores/app'
import { whatsNewOpen } from '../stores/whatsnew'

const CarrelMarkdown = defineAsyncComponent(() => import('./CarrelMarkdown.vue'))

const md = ref('')
const open = computed({ get: () => whatsNewOpen.value, set: (v: boolean) => (whatsNewOpen.value = v) })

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
      try {
        // The dialog title already says what this is: drop the file's own
        // "# Changelog" heading and intro, start at the first version.
        const m = (await api.changelog()).markdown
        const i = m.indexOf('\n## ')
        md.value = i >= 0 ? m.slice(i + 1) : m
      } catch {
        md.value = ''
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
      <div v-if="!md" class="space-y-2.5 py-2" aria-busy="true">
        <USkeleton class="h-5 w-1/3" />
        <USkeleton class="h-4 w-full" />
        <USkeleton class="h-4 w-5/6" />
      </div>
      <div v-else class="min-h-0"><CarrelMarkdown :source="md" course="" compact /></div>
    </template>
  </UModal>
</template>
