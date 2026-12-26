<script setup lang="ts">
definePageMeta({ name: 'sources', tab: true })
import ButlerSpot from '~/components/ButlerSpot.vue'
import { computed, onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import CarrelMarkdown from '~/components/CarrelMarkdown.vue'
import JobButton from '~/components/JobButton.vue'
import JobLog from '~/components/JobLog.vue'
import MaterialsPanel from '~/components/MaterialsPanel.vue'
import { api } from '~/api/client'
import { onDevice } from '~/stores/app'
import { useCourse } from '~/stores/course'
import { useDataCacheStore } from '~/stores/cache'
import { findJob, isActive, onChanged, onJob, startJob } from '~/stores/jobs'
import { reportError, toast } from '~/stores/toasts'
import { confirmDialog } from '~/stores/confirm'

const { t } = useI18n()
const ctx = useCourse()
const cache = useDataCacheStore()
const id = computed(() => ctx.id.value)
const cachedRes = cache.peek<{ markdown: string }>(`course:${id.value}:resources`)
const md = ref<string | null>(cachedRes ? cachedRes.markdown : null)
const editing = ref(false)
const draft = ref('')
const saving = ref(false)
const job = findJob('resources.find', id.value)

async function load(force = false) {
  const key = `course:${id.value}:resources`
  try {
    const res = await cache.swr(key, () => api.resources(id.value), { force }, (next) => {
      md.value = next.markdown
    })
    md.value = res.markdown
  } catch {
    if (md.value === null) md.value = ''
  }
}
onMounted(() => void load(false))
onChanged((e) => {
  if (e.course === id.value && e.what === 'course') void load(true)
})
onJob((j, prev) => {
  if (j.course === id.value && (j.type === 'resources.find' || j.type === 'course.plan') && prev && isActive(prev) && !isActive(j)) void load(true)
})

function openEdit() {
  draft.value = md.value ?? ''
  editing.value = true
}
async function saveResources() {
  const prev = md.value
  saving.value = true
  md.value = draft.value
  try {
    const r = await api.updateResources(id.value, draft.value)
    md.value = r.markdown
    cache.set(`course:${id.value}:resources`, r)
    editing.value = false
    toast({ kind: 'ok', title: t('lifecycle.resourcesSaved') })
  } catch (e) {
    md.value = prev
    reportError(e)
  } finally {
    saving.value = false
  }
}
async function clearResources() {
  const ok = await confirmDialog({ title: t('lifecycle.clearResources'), confirmLabel: t('lifecycle.delete'), danger: true })
  if (!ok) return
  const prev = md.value
  md.value = ''
  editing.value = false
  try {
    const res = await api.deleteResources(id.value)
    cache.set(`course:${id.value}:resources`, { markdown: '' })
    if (!res.already_deleted) toast({ kind: 'ok', title: t('lifecycle.deletedToast', { label: t('tabs.sources') }) })
  } catch (e) {
    md.value = prev
    reportError(e)
  }
}
</script>

<template>
  <div class="sources">
    <MaterialsPanel v-if="ctx.course.value!.mode !== 'sources'" :course="id" />

    <div class="s-head">
      <p class="muted small s-intro">{{ $t(`sources.intro.${ctx.course.value!.mode}`) }}</p>
      <div class="row">
        <UButton v-if="!onDevice()" variant="ghost" size="xs" icon="i-lucide-pencil" @click="editing ? (editing = false) : openEdit()">
          {{ $t('lifecycle.editResources') }}
        </UButton>
        <UButton v-if="!onDevice() && md?.trim()" variant="ghost" color="error" size="xs" icon="i-lucide-trash-2" @click="clearResources">
          {{ $t('lifecycle.clearResources') }}
        </UButton>
        <JobButton :job="job" :label="$t('sources.find')" :running-label="$t('sources.finding')" icon="search" variant="small" @start="startJob('resources.find', id, ctx.withAttach())" />
      </div>
    </div>
    <div v-if="job" class="log-wrap"><JobLog :job="job" :tail="8" /></div>
    <form v-if="editing" class="sheet mb-4 p-4 space-y-3" @submit.prevent="saveResources">
      <UTextarea v-model="draft" :rows="12" class="w-full font-mono text-sm" />
      <div class="row">
        <UButton type="submit" color="primary" size="sm" :loading="saving">{{ $t('lifecycle.save') }}</UButton>
        <UButton type="button" variant="ghost" size="sm" @click="editing = false">{{ $t('lifecycle.cancel') }}</UButton>
      </div>
    </form>
    <article v-if="md?.trim()" class="sheet paper">
      <CarrelMarkdown :source="md" :course="id" />
    </article>
    <UEmpty v-else-if="md !== null && !editing" :title="$t('sources.emptyTitle')" :description="$t('sources.emptyBody')">
      <template #leading><ButlerSpot act="search" :size="128" icon="i-lucide-library" /></template>
    </UEmpty>
  </div>
</template>

<style scoped>
.sources { min-width: 0; container-type: inline-size; }
.s-head { display: flex; gap: 12px 18px; justify-content: space-between; align-items: center; flex-wrap: wrap; margin-bottom: 18px; }
.s-head .row { flex-wrap: wrap; }
.s-intro { margin: 0; flex: 1 1 32ch; max-width: 60ch; min-width: 0; line-height: 1.6; }
.log-wrap { margin-bottom: 18px; }
.paper { border-radius: var(--radius-xl); padding: clamp(18px, 4cqi, 40px) clamp(16px, 5cqi, 56px); }
.paper :deep(.prose) { max-width: var(--measure); margin-inline: auto; }
</style>
