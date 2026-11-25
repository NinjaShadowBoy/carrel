<script setup lang="ts">
definePageMeta({ name: 'sources', tab: true })
import { computed, onMounted, ref } from 'vue'
import CarrelMarkdown from '~/components/CarrelMarkdown.vue'
import JobButton from '~/components/JobButton.vue'
import JobLog from '~/components/JobLog.vue'
import MaterialsPanel from '~/components/MaterialsPanel.vue'
import { api } from '~/api/client'
import { useCourse } from '~/stores/course'
import { findJob, isActive, onChanged, onJob, startJob } from '~/stores/jobs'

const ctx = useCourse()
const id = computed(() => ctx.id.value)
const md = ref<string | null>(null)
const job = findJob('resources.find', id.value)

async function load() {
  try {
    md.value = (await api.resources(id.value)).markdown
  } catch {
    md.value = ''
  }
}
onMounted(load)
onChanged((e) => {
  if (e.course === id.value && e.what === 'course') void load()
})
onJob((j, prev) => {
  if (j.course === id.value && (j.type === 'resources.find' || j.type === 'course.plan') && prev && isActive(prev) && !isActive(j)) void load()
})
</script>

<template>
  <div class="sources">
    <MaterialsPanel v-if="ctx.course.value!.mode !== 'sources'" :course="id" />

    <div class="s-head">
      <p class="muted small s-intro">{{ $t(`sources.intro.${ctx.course.value!.mode}`) }}</p>
      <JobButton :job="job" :label="$t('sources.find')" :running-label="$t('sources.finding')" icon="search" variant="small" @start="startJob('resources.find', id, ctx.withAttach())" />
    </div>
    <div v-if="job" class="log-wrap"><JobLog :job="job" :tail="8" /></div>
    <article v-if="md?.trim()" class="sheet paper">
      <CarrelMarkdown :source="md" :course="id" />
    </article>
    <UEmpty v-else-if="md !== null" icon="i-lucide-library" :title="$t('sources.emptyTitle')" :description="$t('sources.emptyBody')" />
  </div>
</template>

<style scoped>
.sources { max-width: 860px; }
.s-head { display: flex; gap: 18px; justify-content: space-between; align-items: center; flex-wrap: wrap; margin-bottom: 18px; }
.s-intro { margin: 0; max-width: 60ch; }
.log-wrap { margin-bottom: 18px; }
.paper { padding: clamp(18px, 4vw, 40px) clamp(16px, 5vw, 56px); }
</style>
