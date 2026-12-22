<script setup lang="ts">
definePageMeta({ name: 'reference', tab: true })
import { computed, onMounted, reactive, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import CarrelMarkdown from '~/components/CarrelMarkdown.vue'
import JobButton from '~/components/JobButton.vue'
import { canStart, onDevice } from '~/stores/app'
import { api } from '~/api/client'
import type { Lang, ReferenceEntry, ReferenceSheet } from '~/api/types'
import { useCourse } from '~/stores/course'
import { useDataCacheStore } from '~/stores/cache'
import { isActive, jobList, onChanged, onJob, startJob } from '~/stores/jobs'
import { reportError, toast } from '~/stores/toasts'
import { confirmDialog } from '~/stores/confirm'

const { t } = useI18n()
const ctx = useCourse()
const cache = useDataCacheStore()
const route = useRoute()
const router = useRouter()
const id = computed(() => ctx.id.value)
const initialList = cache.peek<ReferenceEntry[]>(`course:${id.value}:references`)
const list = ref<ReferenceEntry[]>(initialList ?? [])
const loaded = ref(!!initialList)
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

async function loadList(force = false) {
  const key = `course:${id.value}:references`
  try {
    list.value = await cache.swr(key, () => api.references(id.value), { force }, (next) => {
      list.value = next
    })
  } catch {
    if (!list.value.length) list.value = []
  } finally {
    loaded.value = true
  }
}
async function loadSheet(force = false) {
  if (!slug.value) {
    sheet.value = null
    return
  }
  const key = `course:${id.value}:reference:${slug.value}:${lang.value ?? ''}`
  const cached = cache.peek<ReferenceSheet>(key)
  sheet.value = cached
  try {
    sheet.value = await cache.swr(key, () => api.reference(id.value, slug.value, lang.value), { force }, (next) => {
      sheet.value = next
    })
  } catch {
    if (!cached) sheet.value = null
  }
}
onMounted(async () => {
  await loadList(false)
  if (!slug.value && list.value.length && window.matchMedia('(min-width: 860px)').matches) {
    void router.replace({ name: 'reference', params: { id: id.value, slug: list.value[0].slug } })
  }
})
watch([slug, lang], () => void loadSheet(false), { immediate: true })
onChanged((e) => {
  if (e.course === id.value && e.what === 'course') void loadList(true)
})
onJob((j, prev) => {
  if (j.type === 'reference.create' && j.course === id.value && prev && isActive(prev) && !isActive(j)) void loadList(true)
})

async function create() {
  const tp = topic.value.trim()
  if (!tp) return
  if (await startJob('reference.create', id.value, ctx.withAttach({ topic: tp }))) topic.value = ''
}

const creatingManual = ref(false)
const savingSheet = ref(false)
const editingSheet = ref(false)
const sheetForm = reactive({ title: '', slug: '', markdown: '' })

function openManualCreate() {
  editingSheet.value = false
  sheetForm.title = ''
  sheetForm.slug = ''
  sheetForm.markdown = ''
  creatingManual.value = !creatingManual.value
}
async function submitManualCreate() {
  if (!sheetForm.title.trim() && !sheetForm.markdown.trim()) return
  savingSheet.value = true
  try {
    const created = await api.createReference(id.value, {
      title: sheetForm.title.trim() || undefined,
      slug: sheetForm.slug.trim() || undefined,
      lang: ctx.lang.value,
      markdown: sheetForm.markdown || `# ${sheetForm.title.trim()}\n`,
    })
    creatingManual.value = false
    await loadList()
    await router.push({ name: 'reference', params: { id: id.value, slug: created.slug } })
    toast({ kind: 'ok', title: t('lifecycle.sheetSaved') })
  } catch (e) {
    reportError(e)
  } finally {
    savingSheet.value = false
  }
}
function openEditSheet() {
  if (!sheet.value) return
  sheetForm.title = entry.value?.title ?? sheet.value.slug
  sheetForm.slug = sheet.value.slug
  sheetForm.markdown = sheet.value.markdown
  editingSheet.value = true
}
async function saveSheetEdit() {
  if (!sheet.value) return
  const prev = { ...sheet.value }
  savingSheet.value = true
  sheet.value = { ...sheet.value, markdown: sheetForm.markdown }
  try {
    const updated = await api.updateReference(id.value, prev.slug, {
      title: sheetForm.title.trim() || undefined,
      new_slug: sheetForm.slug.trim() && sheetForm.slug.trim() !== prev.slug ? sheetForm.slug.trim() : undefined,
      lang: prev.lang,
      markdown: sheetForm.markdown,
    })
    sheet.value = updated
    editingSheet.value = false
    await loadList()
    if (updated.slug !== prev.slug) {
      await router.replace({ name: 'reference', params: { id: id.value, slug: updated.slug } })
    }
    toast({ kind: 'ok', title: t('lifecycle.sheetSaved') })
  } catch (e) {
    sheet.value = prev
    reportError(e)
  } finally {
    savingSheet.value = false
  }
}
async function removeSheet() {
  if (!sheet.value) return
  const targetSlug = sheet.value.slug
  const targetLang = sheet.value.lang
  const label = entry.value?.title || targetSlug
  const ok = await confirmDialog({ title: t('lifecycle.delete'), description: label, confirmLabel: t('lifecycle.delete'), danger: true })
  if (!ok) return
  const prevList = [...list.value]
  list.value = list.value.filter((e) => e.slug !== targetSlug)
  try {
    const res = await api.deleteReference(id.value, targetSlug, targetLang)
    await loadList()
    await router.replace({ name: 'reference', params: { id: id.value } })
    if (!res.already_deleted) toast({ kind: 'ok', title: t('lifecycle.deletedToast', { label }) })
  } catch (e) {
    list.value = prevList
    reportError(e)
  }
}
</script>

<template>
  <div class="ref" :class="{ viewing: !!slug }">
    <aside class="ref-list">
      <form v-if="canStart('reference.create')" class="create" @submit.prevent="create">
        <label class="label" for="ref-topic">{{ $t('reference.create') }}</label>
        <UInput id="ref-topic" v-model="topic" class="w-full" :placeholder="$t('reference.topicPh')" />
        <div class="row">
          <JobButton class="justify-self-start" :job="job" :label="$t('reference.createBtn')" :running-label="$t('reference.writing')" variant="small" icon="plus" :disabled="!topic.trim()" @start="create" />
          <UButton v-if="!onDevice()" type="button" variant="ghost" size="xs" icon="i-lucide-file-plus-2" @click="openManualCreate">
            {{ $t('lifecycle.newSheet') }}
          </UButton>
        </div>
      </form>
      <UButton v-else-if="!onDevice()" variant="soft" size="sm" icon="i-lucide-file-plus-2" class="mb-3 w-full" @click="openManualCreate">
        {{ $t('lifecycle.newSheet') }}
      </UButton>
      <form v-if="creatingManual" class="sheet mb-4 p-3 space-y-2.5" @submit.prevent="submitManualCreate">
        <label class="field">
          <span class="label">{{ $t('lifecycle.sheetTitle') }}</span>
          <UInput v-model="sheetForm.title" size="sm" class="w-full" autofocus required />
        </label>
        <label class="field">
          <span class="label">{{ $t('lifecycle.sheetSlug') }}</span>
          <UInput v-model="sheetForm.slug" size="sm" class="w-full" />
        </label>
        <label class="field">
          <span class="label">{{ $t('lifecycle.lessonContent') }}</span>
          <UTextarea v-model="sheetForm.markdown" :rows="5" class="w-full font-mono text-xs" />
        </label>
        <div class="row">
          <UButton type="submit" color="primary" size="xs" :loading="savingSheet">{{ $t('lifecycle.save') }}</UButton>
          <UButton type="button" variant="ghost" size="xs" @click="creatingManual = false">{{ $t('lifecycle.cancel') }}</UButton>
        </div>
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
    <article class="ref-view" :class="{ paper: sheet }">
      <UButton v-if="slug" :to="{ name: 'reference', params: { id } }" variant="ghost" size="xs" icon="i-lucide-arrow-left" class="mobile-back">{{ $t('tabs.reference') }}</UButton>
      <template v-if="sheet">
        <div class="mb-3 flex flex-wrap items-center gap-2">
          <UBadge v-if="sheet.lang !== ctx.lang.value" variant="outline" size="sm" class="uppercase tracking-[0.06em]">{{ sheet.lang }}</UBadge>
          <span class="spacer"></span>
          <UButton v-if="!onDevice()" variant="ghost" size="xs" icon="i-lucide-pencil" @click="editingSheet ? (editingSheet = false) : openEditSheet()">
            {{ $t('lifecycle.editSheet') }}
          </UButton>
          <UButton v-if="!onDevice()" variant="ghost" color="error" size="xs" icon="i-lucide-trash-2" @click="removeSheet">
            {{ $t('lifecycle.deleteSheet') }}
          </UButton>
        </div>
        <form v-if="editingSheet" class="sheet mb-4 p-4 space-y-3" @submit.prevent="saveSheetEdit">
          <div class="grid gap-3 sm:grid-cols-2">
            <label class="field">
              <span class="label">{{ $t('lifecycle.sheetTitle') }}</span>
              <UInput v-model="sheetForm.title" class="w-full" required />
            </label>
            <label class="field">
              <span class="label">{{ $t('lifecycle.sheetSlug') }}</span>
              <UInput v-model="sheetForm.slug" class="w-full" />
            </label>
          </div>
          <label class="field">
            <span class="label">{{ $t('lifecycle.lessonContent') }}</span>
            <UTextarea v-model="sheetForm.markdown" :rows="12" class="w-full font-mono text-sm" />
          </label>
          <div class="row">
            <UButton type="submit" color="primary" size="sm" :loading="savingSheet">{{ $t('lifecycle.save') }}</UButton>
            <UButton type="button" variant="ghost" size="sm" @click="editingSheet = false">{{ $t('lifecycle.cancel') }}</UButton>
          </div>
        </form>
        <CarrelMarkdown v-else :source="sheet.markdown" :course="id" :lang="sheet.lang" />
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
.ref { display: grid; container-type: inline-size; grid-template-columns: 280px minmax(0, 1fr); gap: 24px; align-items: start; }
.ref-list { position: sticky; top: calc(var(--header-h) + 18px); min-width: 0; }
.create { display: grid; gap: 9px; padding: 15px; border: 1px solid var(--rule); border-radius: var(--radius-xl); background: var(--surface); box-shadow: var(--shadow-xs); margin-bottom: 18px; }
.create .label { margin: 0; }
.ref-item {
  display: flex; flex-direction: column; gap: 2px; padding: 10px 12px; overflow-wrap: anywhere;
  border: 1px solid transparent; border-radius: 9px; text-decoration: none; color: var(--ink);
  transition: background-color var(--t-fast), border-color var(--t-fast);
}
.ref-item:hover { background: var(--primary-soft); text-decoration: none; }
.ref-item[aria-current="page"] { border-color: color-mix(in srgb, var(--primary) 35%, transparent); background: var(--primary-soft); font-weight: 500; }
.ref-view { min-width: 0; }
.paper { background: var(--surface); border: 1px solid var(--rule); border-radius: var(--radius-xl); padding: clamp(16px, 3cqi, 32px); }
.mobile-back { display: none; }
@container (max-width: 760px) {
  .ref-list, .ref-view { grid-column: 1 / -1; }
  .ref-list { position: static; }
  .ref.viewing .ref-list { display: none; }
  .ref:not(.viewing) .ref-view { display: none; }
  .mobile-back { display: inline-flex; margin-left: -8px; margin-bottom: 10px; }
}
</style>
