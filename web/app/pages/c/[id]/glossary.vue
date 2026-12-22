<script setup lang="ts">
definePageMeta({ name: 'glossary', tab: true })
import { computed, nextTick, onBeforeUnmount, onMounted, reactive, ref, watch } from 'vue'
import { useRoute } from 'vue-router'
import { useI18n } from 'vue-i18n'
import Tx from '~/components/Tx.vue'
import GlossaryDrill from '~/components/glossary/GlossaryDrill.vue'
import { api, courseFileUrl } from '~/api/client'
import type { Glossary, GlossaryTerm, Lang } from '~/api/types'
import { onDevice } from '~/stores/app'
import { useCourse } from '~/stores/course'
import { useDataCacheStore } from '~/stores/cache'
import { onChanged } from '~/stores/jobs'
import { reportError, toast } from '~/stores/toasts'
import { confirmDialog } from '~/stores/confirm'
import { renderInline } from '~/lib/markdown'
import { searchable, tx } from '~/lib/text'

const { t } = useI18n()
const ctx = useCourse()
const cache = useDataCacheStore()
const route = useRoute()
const id = computed(() => ctx.id.value)
const g = ref<Glossary | null>(cache.peek<Glossary>(`course:${id.value}:glossary`))
const qInput = ref('')
const q = ref('')
let searchTimer: ReturnType<typeof setTimeout> | null = null
watch(qInput, (val) => {
  if (searchTimer) clearTimeout(searchTimer)
  if (!val) {
    q.value = ''
    return
  }
  searchTimer = setTimeout(() => {
    q.value = val
  }, 120)
})
onBeforeUnmount(() => {
  if (searchTimer) clearTimeout(searchTimer)
})
const error = ref<string | null>(null)
const drilling = ref(false)
watch(() => route.query.drill, (v) => { if (v === '1') drilling.value = true }, { immediate: true })
const highlightedId = computed(() => {
  const qTerm = typeof route.query.term === 'string' ? route.query.term : ''
  if (qTerm) return qTerm
  return route.hash.startsWith('#term-') ? route.hash.slice(6) : ''
})
watch([highlightedId, g], async ([hid]) => {
  if (!hid || !g.value) return
  await nextTick()
  document.getElementById(`term-${hid}`)?.scrollIntoView({ block: 'center' })
})

const formOpen = ref(false)
const editingId = ref<string | null>(null)
const savingTerm = ref(false)
const termForm = reactive<{ term: Record<string, string>; def: Record<string, string>; source: string }>({
  term: {},
  def: {},
  source: '',
})

function openAddTerm() {
  editingId.value = null
  termForm.term = {}
  termForm.def = {}
  for (const l of langs.value) {
    termForm.term[l] = ''
    termForm.def[l] = ''
  }
  termForm.source = ''
  formOpen.value = true
}

function openEditTerm(item: GlossaryTerm) {
  editingId.value = item.id
  termForm.term = {}
  termForm.def = {}
  for (const l of langs.value) {
    termForm.term[l] = typeof item.term === 'string' ? (l === ctx.primary.value ? item.term : '') : (item.term[l] ?? '')
    termForm.def[l] =
      typeof item.definition === 'string'
        ? (l === ctx.primary.value ? item.definition : '')
        : (item.definition[l] ?? '')
  }
  termForm.source = item.source ?? ''
  formOpen.value = true
}

async function saveTerm() {
  const buildText = (rec: Record<string, string>) => {
    const filled = langs.value.filter((l) => rec[l]?.trim())
    if (langs.value.length === 1) return (rec[langs.value[0]] ?? '').trim()
    const out: Partial<Record<Lang, string>> = {}
    for (const l of filled) out[l] = rec[l].trim()
    return out
  }
  const hasTerm = langs.value.some((l) => termForm.term[l]?.trim())
  const hasDef = langs.value.some((l) => termForm.def[l]?.trim())
  if (!hasTerm || !hasDef) return
  const payload = {
    term: buildText(termForm.term),
    definition: buildText(termForm.def),
    source: termForm.source.trim() || undefined,
  }
  savingTerm.value = true
  try {
    if (editingId.value) {
      const updated = await api.updateGlossaryTerm(id.value, editingId.value, payload)
      if (g.value) {
        const i = g.value.terms.findIndex((x) => x.id === updated.id)
        if (i >= 0) g.value.terms[i] = updated
      }
    } else {
      const created = await api.createGlossaryTerm(id.value, payload)
      if (g.value) g.value.terms.push(created)
      else g.value = { terms: [created] }
    }
    formOpen.value = false
    editingId.value = null
  } catch (e) {
    reportError(e)
  } finally {
    savingTerm.value = false
  }
}

async function removeTerm(item: GlossaryTerm) {
  if (!g.value) return
  const label = tx(item.term, ctx.lang.value, ctx.primary.value) || item.id
  const ok = await confirmDialog({ title: t('lifecycle.delete'), description: label, confirmLabel: t('lifecycle.delete'), danger: true })
  if (!ok) return
  const prev = [...g.value.terms]
  g.value.terms = g.value.terms.filter((x) => x.id !== item.id)
  try {
    const res = await api.deleteGlossaryTerm(id.value, item.id)
    if (!res.already_deleted) toast({ kind: 'ok', title: t('lifecycle.deletedToast', { label }) })
  } catch (e) {
    if (g.value) g.value.terms = prev
    reportError(e)
  }
}

async function load(force = false) {
  const key = `course:${id.value}:glossary`
  try {
    g.value = await cache.swr(key, () => api.glossary(id.value), { force }, (next) => {
      g.value = next
    })
    error.value = null
  } catch (e) {
    if (!g.value) error.value = e instanceof Error ? e.message : String(e)
  }
}
onMounted(() => void load(false))
onChanged((e) => {
  if (e.course === id.value && e.what === 'glossary') void load(true)
})

const langs = computed<Lang[]>(() => {
  const c = ctx.course.value!
  return [c.primary_language, ...c.languages.filter((l) => l !== c.primary_language)]
})
const terms = computed(() => {
  const needle = q.value.trim().toLowerCase()
  const list = g.value?.terms ?? []
  const filtered = needle ? list.filter((t) => searchable(t.term).includes(needle) || searchable(t.definition).includes(needle)) : list
  const l = ctx.lang.value
  return [...filtered].sort((a, b) => tx(a.term, l, ctx.primary.value).localeCompare(tx(b.term, l, ctx.primary.value), l))
})
const lessonTitle = (lid: string) => {
  for (const m of ctx.course.value?.syllabus?.modules ?? []) {
    const l = m.lessons.find((x) => x.id === lid)
    if (l) return l.title
  }
  return lid
}
const termIn = (t: Glossary['terms'][number], l: Lang) =>
  typeof t.term === 'string' ? (l === ctx.primary.value ? t.term : '') : (t.term[l] ?? '')
const sourceHref = (s: string) => {
  // "GDGE/5-DistributedTransactions.pdf p.24" -> file link with #page=24
  const m = /^(.*?\.\w+)(?:\s+p\.?\s*(\d+))?/.exec(s.trim())
  if (!m) return null
  return courseFileUrl(id.value, m[1] + (m[2] ? `#page=${m[2]}` : ''))
}
</script>

<template>
  <div class="glossary">
    <div class="g-head">
      <div class="search">
        <label class="sr-only" for="g-search">{{ $t('glossary.search') }}</label>
        <UInput id="g-search" v-model="qInput" type="search" icon="i-lucide-search" class="w-full" :placeholder="$t('glossary.search')">
          <template v-if="qInput" #trailing>
            <UButton
              variant="ghost"
              color="neutral"
              size="xs"
              square
              icon="i-lucide-x"
              :aria-label="$t('ux.clearSearch')"
              @click="qInput = ''"
            />
          </template>
        </UInput>
      </div>
      <p class="small muted">{{ $t('glossary.count', terms.length) }}</p>
      <div class="row">
        <UButton v-if="!onDevice()" variant="soft" size="sm" icon="i-lucide-plus" @click="openAddTerm">
          {{ $t('lifecycle.addTerm') }}
        </UButton>
        <UButton
          v-if="(g?.terms.length ?? 0) >= 2"
          icon="i-lucide-layers"
          color="primary"
          variant="soft"
          size="sm"
          :title="$t('glossary.drill.button')"
          @click="drilling = !drilling"
        >
          {{ $t('glossary.drill.button') }}
        </UButton>
      </div>
    </div>

    <form v-if="formOpen && !onDevice()" class="sheet mb-4 p-4 space-y-3" @submit.prevent="saveTerm">
      <p class="m-0 text-sm font-semibold">{{ editingId ? $t('lifecycle.editTerm') : $t('lifecycle.addTerm') }}</p>
      <div class="grid gap-3 sm:grid-cols-2">
        <label v-for="l in langs" :key="`term-${l}`" class="field">
          <span class="label">{{ t('lifecycle.termLabel', { lang: t(`lang.${l}`) }) }}</span>
          <UInput v-model="termForm.term[l]" class="w-full" :autofocus="l === ctx.primary.value" :required="l === ctx.primary.value" />
        </label>
      </div>
      <div class="grid gap-3 sm:grid-cols-2">
        <label v-for="l in langs" :key="`def-${l}`" class="field">
          <span class="label">{{ t('lifecycle.definitionLabel', { lang: t(`lang.${l}`) }) }}</span>
          <UTextarea v-model="termForm.def[l]" :rows="2" class="w-full" :required="l === ctx.primary.value" />
        </label>
      </div>
      <label class="field">
        <span class="label">{{ $t('lifecycle.termSource') }}</span>
        <UInput v-model="termForm.source" class="w-full" />
      </label>
      <div class="row">
        <UButton type="submit" color="primary" size="sm" :loading="savingTerm">{{ $t('lifecycle.save') }}</UButton>
        <UButton type="button" variant="ghost" size="sm" @click="formOpen = false">{{ $t('lifecycle.cancel') }}</UButton>
      </div>
    </form>
    <GlossaryDrill
      v-if="drilling && (g?.terms.length ?? 0) >= 2"
      :terms="g?.terms ?? []"
      :course="id"
      :lang="ctx.lang.value"
      :primary="ctx.primary.value"
      :langs="langs"
      @close="drilling = false"
    />
    <UAlert v-else-if="error" color="error" icon="i-lucide-circle-alert" class="my-3.5" :description="error" />
    <UEmpty v-else-if="g && !g.terms.length" icon="i-lucide-book-a" :title="$t('glossary.emptyTitle')" :description="$t('glossary.emptyBody')" />
    <div v-else class="table-scroll">
      <table class="gl w-full text-sm">
        <thead>
          <tr>
            <th v-for="l in langs" :key="l" scope="col" class="text-left text-xs font-medium text-muted">{{ $t(`lang.${l}`) }}</th>
            <th scope="col" class="text-left text-xs font-medium text-muted">{{ $t('glossary.definition') }}</th>
            <th v-if="!onDevice()" scope="col" class="w-20"><span class="sr-only">{{ $t('lifecycle.edit') }}</span></th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="item in terms" :key="item.id" :id="`term-${item.id}`" :class="{ highlighted: highlightedId === item.id }">
            <td v-for="(l, i) in langs" :key="l" class="term" :class="{ first: i === 0 }" :lang="l" :data-lang="$t(`lang.${l}`)">
              {{ termIn(item, l) || '–' }}
            </td>
            <td class="def">
              <span v-html="renderInline(tx(item.definition, ctx.lang.value, ctx.primary.value), id)"></span>
              <UBadge v-if="typeof item.definition !== 'string' && !item.definition[ctx.lang.value]" variant="outline" size="sm" class="ms-1 uppercase tracking-[0.06em]">{{ ctx.primary.value }}</UBadge>
              <span v-if="item.lessons?.length || item.source" class="refs small">
                <RouterLink v-for="lid in item.lessons ?? []" :key="lid" :to="{ name: 'lesson', params: { id, lid } }"><Tx :t="lessonTitle(lid)" no-tag /></RouterLink>
                <a v-if="item.source && sourceHref(item.source)" :href="sourceHref(item.source)!" target="_blank" rel="noopener" class="src">{{ item.source }}</a>
                <span v-else-if="item.source" class="src">{{ item.source }}</span>
              </span>
            </td>
            <td v-if="!onDevice()" class="g-acts whitespace-nowrap text-right">
              <UButton variant="ghost" color="neutral" size="xs" square icon="i-lucide-pencil" :aria-label="$t('lifecycle.edit')" :title="$t('lifecycle.edit')" @click="openEditTerm(item)" />
              <UButton variant="ghost" color="neutral" size="xs" square icon="i-lucide-trash-2" :aria-label="$t('lifecycle.delete')" :title="$t('lifecycle.delete')" @click="removeTerm(item)" />
            </td>
          </tr>
        </tbody>
      </table>
    </div>
  </div>
</template>

<style scoped>
.glossary { min-width: 0; container-type: inline-size; }
.g-head { display: flex; align-items: center; gap: 12px 16px; justify-content: space-between; flex-wrap: wrap; margin-bottom: 14px; }
.g-head .row { flex-wrap: wrap; }
.search { position: relative; flex: 1; max-width: 420px; min-width: min(100%, 200px); }
.table-scroll { border: 1px solid var(--rule); border-radius: var(--radius-xl); background: var(--surface); box-shadow: var(--shadow-xs); }
.gl th { padding: 12px 16px; background: color-mix(in srgb, var(--surface-2) 60%, var(--surface)); }
.gl tbody tr { transition: background-color var(--t-fast); }
.gl tbody tr:hover { background: color-mix(in srgb, var(--surface-2) 60%, transparent); }
.gl td { padding: 16px; overflow-wrap: anywhere; border-top: 1px solid var(--rule); vertical-align: top; text-align: left; }
.term { font: 400 1.05rem/1.35 var(--serif); max-width: 24ch; }
.term.first { font-weight: 600; }
.def { font: 400 1rem/1.5 var(--serif); min-width: 280px; }
.refs { display: flex; flex-wrap: wrap; align-items: center; gap: 6px 10px; margin-top: 8px; font-family: var(--sans); }
.src {
  font-family: var(--mono); font-size: 11px; color: var(--muted);
  padding: 1px 6px; border-radius: var(--radius-s); background: var(--surface-2);
  text-decoration: none;
}
a.src { color: var(--primary); background: var(--primary-soft); }
a.src:hover { background: color-mix(in srgb, var(--primary) 16%, var(--surface)); }
tr.highlighted { background: var(--primary-soft); }
/* Phone: each term becomes a card (terms side by side with their
   language, then the definition), so nothing scrolls sideways. */
@container (max-width: 680px) {
  .search { flex-basis: 100%; max-width: none; }
  .gl thead { display: none; }
  .gl, .gl tbody { display: block; }
  .gl tr { display: flex; flex-wrap: wrap; gap: 2px 18px; padding: 16px; }
  .gl tr + tr { border-top: 1px solid var(--rule); }
  .gl td { display: block; padding: 0; border: 0; }
  .term { max-width: 100%; }
  .term::before { content: attr(data-lang); display: block; font: 500 11px/1.4 var(--sans); color: var(--muted); }
  .def { flex-basis: 100%; min-width: 0; margin-top: 6px; }
  .gl .g-acts { flex-basis: 100%; display: flex; justify-content: flex-end; gap: 4px; margin-top: 6px; }
  .refs a { padding: 6px 0; }
}
@media (pointer: coarse) {
  .g-acts :deep(button) { min-width: 44px; min-height: 44px; }
}
</style>
