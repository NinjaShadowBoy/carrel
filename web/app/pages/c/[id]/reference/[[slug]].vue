<script setup lang="ts">
definePageMeta({ name: 'reference', tab: true })
import { computed, onMounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import CarrelMarkdown from '~/components/CarrelMarkdown.vue'
import JobButton from '~/components/JobButton.vue'
import { canStart } from '~/stores/app'
import { api } from '~/api/client'
import type { Lang, ReferenceEntry, ReferenceSheet } from '~/api/types'
import { useCourse } from '~/stores/course'
import { isActive, jobList, onChanged, onJob, startJob } from '~/stores/jobs'

const ctx = useCourse()
const route = useRoute()
const router = useRouter()
const id = computed(() => ctx.id.value)
const list = ref<ReferenceEntry[]>([])
const loaded = ref(false)
const sheet = ref<ReferenceSheet | null>(null)
const topic = ref('')
const slug = computed(() => (typeof route.params.slug === 'string' ? route.params.slug : ''))
const entry = computed(() => list.value.find((e) => e.slug === slug.value))
const lang = computed<Lang | undefined>(() => {
  const e = entry.value
  if (!e) return undefined
  return e.langs.includes(ctx.lang.value) ? ctx.lang.value : e.langs[0]
})
const job = computed(() => jobList.value.find((j) => j.type === 'reference.create' && j.course === id.value && isActive(j)))

async function loadList() {
  try {
    list.value = await api.references(id.value)
  } catch {
    list.value = []
  } finally {
    loaded.value = true
  }
}
async function loadSheet() {
  sheet.value = null
  if (!slug.value) return
  try {
    sheet.value = await api.reference(id.value, slug.value, lang.value)
  } catch {
    sheet.value = null
  }
}
onMounted(async () => {
  await loadList()
  if (!slug.value && list.value.length && window.matchMedia('(min-width: 860px)').matches) {
    void router.replace({ name: 'reference', params: { id: id.value, slug: list.value[0].slug } })
  }
})
watch([slug, lang], loadSheet, { immediate: true })
onChanged((e) => {
  if (e.course === id.value && e.what === 'course') void loadList()
})
onJob((j, prev) => {
  if (j.type === 'reference.create' && j.course === id.value && prev && isActive(prev) && !isActive(j)) void loadList()
})

async function create() {
  const tp = topic.value.trim()
  if (!tp) return
  if (await startJob('reference.create', id.value, ctx.withAttach({ topic: tp }))) topic.value = ''
}
</script>

<template>
  <div class="ref" :class="{ viewing: !!slug }">
    <aside class="ref-list">
      <form v-if="canStart('reference.create')" class="create" @submit.prevent="create">
        <label class="label" for="ref-topic">{{ $t('reference.create') }}</label>
        <UInput id="ref-topic" v-model="topic" class="w-full" :placeholder="$t('reference.topicPh')" />
        <JobButton class="justify-self-start" :job="job" :label="$t('reference.createBtn')" :running-label="$t('reference.writing')" variant="small" icon="plus" :disabled="!topic.trim()" @start="create" />
      </form>
      <p v-if="loaded && !list.length" class="small muted">{{ $t('reference.none') }}</p>
      <nav :aria-label="$t('tabs.reference')">
        <RouterLink
          v-for="e in list"
          :key="e.slug"
          :to="{ name: 'reference', params: { id, slug: e.slug } }"
          class="ref-item"
          :aria-current="e.slug === slug ? 'page' : undefined"
        >
          <span class="serif">{{ e.title }}</span>
          <span class="small muted">{{ e.langs.join(' · ').toUpperCase() }}</span>
        </RouterLink>
      </nav>
    </aside>
    <article class="ref-view">
      <UButton v-if="slug" :to="{ name: 'reference', params: { id } }" variant="ghost" size="xs" icon="i-lucide-arrow-left" class="mobile-back">{{ $t('tabs.reference') }}</UButton>
      <template v-if="sheet">
        <p v-if="sheet.lang !== ctx.lang.value" class="mb-2 text-sm font-medium text-muted"><UBadge variant="outline" size="sm" class="uppercase">{{ sheet.lang }}</UBadge></p>
        <CarrelMarkdown :source="sheet.markdown" :course="id" :lang="sheet.lang" />
      </template>
      <div v-else-if="slug || !loaded" class="space-y-3" aria-busy="true">
      <USkeleton class="h-8 w-1/2" />
      <USkeleton class="h-4 w-full" />
      <USkeleton class="h-4 w-5/6" />
    </div>
      <UEmpty v-else class="hide-mobile" icon="i-lucide-mouse-pointer-click" :description="$t('reference.pick')" />
    </article>
  </div>
</template>

<style scoped>
.ref { display: grid; grid-template-columns: 280px minmax(0, 1fr); gap: 36px; align-items: start; }
.ref-list { position: sticky; top: 70px; }
.create { display: grid; gap: 9px; padding: 15px; border: 1px dashed var(--rule-strong); border-radius: 10px; background: color-mix(in srgb, var(--surface) 60%, transparent); margin-bottom: 18px; }
.create .label { margin: 0; }
.ref-item {
  display: flex; flex-direction: column; gap: 2px; padding: 10px 12px;
  border: 1px solid transparent; border-radius: 9px; text-decoration: none; color: var(--ink);
  transition: background-color var(--t-fast), border-color var(--t-fast);
}
.ref-item:hover { background: var(--primary-soft); text-decoration: none; }
.ref-item[aria-current="page"] { border-color: color-mix(in srgb, var(--primary) 35%, transparent); background: var(--primary-soft); font-weight: 500; }
.ref-view { max-width: var(--measure); min-width: 0; }
.mobile-back { display: none; }
@media (max-width: 860px) {
  .ref { grid-template-columns: 1fr; }
  .ref-list { position: static; }
  .ref.viewing .ref-list { display: none; }
  .ref:not(.viewing) .ref-view { display: none; }
  .mobile-back { display: inline-flex; margin-left: -8px; margin-bottom: 10px; }
}
</style>
