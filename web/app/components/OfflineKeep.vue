<script setup lang="ts">
// "Keep on this phone" for one course (paired phones, HTTPS only): saves the
// written lessons, glossary and reference sheets for reading without the PC.
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { net } from '../api/client'
import { fmtRelative } from '../lib/format'
import { forgetCourse, keepCourse, offline } from '../stores/offline'
import { reportError, toast } from '../stores/toasts'
import LoadingState from './ui/LoadingState.vue'

const props = defineProps<{ course: string }>()
const { t } = useI18n()

const kept = computed(() => offline.kept[props.course])
const saving = computed(() => offline.saving[props.course])

async function keep() {
  try {
    await keepCourse(props.course)
    toast({ kind: 'ok', title: t('offline.saved', { n: offline.kept[props.course]?.lessons ?? 0 }) })
  } catch (e) {
    reportError(e, t('offline.saveFailed'))
  }
}
async function forget() {
  await forgetCourse(props.course).catch(reportError)
}
</script>

<template>
  <div v-if="offline.supported" class="keep small" role="status">
    <template v-if="saving">
      <LoadingState :label="$t('offline.saving', { done: saving.done, total: saving.total })" />
    </template>
    <template v-else-if="kept">
      <UIcon name="i-lucide-circle-check" class="ok" />
      <span class="grow">{{ $t('offline.kept', { when: fmtRelative(kept.at) }) }}</span>
      <UButton v-if="!net.offline && !net.browserOffline" color="neutral" variant="ghost" size="xs" icon="i-lucide-refresh-cw" @click="keep">{{ $t('offline.update') }}</UButton>
      <UButton color="neutral" variant="ghost" size="xs" @click="forget">{{ $t('offline.remove') }}</UButton>
    </template>
    <UButton v-else-if="!net.offline && !net.browserOffline" color="neutral" size="sm" icon="i-lucide-download" @click="keep">{{ $t('offline.keep') }}</UButton>
  </div>
</template>

<style scoped>
.keep { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; width: 100%; color: var(--muted); }
.keep .ok { color: var(--ok); width: 16px; height: 16px; flex: none; }
.grow { flex: 1; min-width: 140px; }
</style>
