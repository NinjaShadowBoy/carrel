<script setup lang="ts">
definePageMeta({ name: 'glossary', tab: true })
import { computed, onMounted, ref, watch } from 'vue'
import { useRoute } from 'vue-router'
import Tx from '~/components/Tx.vue'
import GlossaryDrill from '~/components/glossary/GlossaryDrill.vue'
import { api, courseFileUrl } from '~/api/client'
import type { Glossary, Lang } from '~/api/types'
import { useCourse } from '~/stores/course'
import { onChanged } from '~/stores/jobs'
import { renderInline } from '~/lib/markdown'
import { searchable, tx } from '~/lib/text'

const ctx = useCourse()
const route = useRoute()
const id = computed(() => ctx.id.value)
const g = ref<Glossary | null>(null)
const q = ref('')
const error = ref<string | null>(null)
const drilling = ref(false)
watch(() => route.query.drill, (v) => { if (v === '1') drilling.value = true }, { immediate: true })

async function load() {
  try {
    g.value = await api.glossary(id.value)
    error.value = null
  } catch (e) {
    error.value = e instanceof Error ? e.message : String(e)
  }
}
onMounted(load)
onChanged((e) => {
  if (e.course === id.value && e.what === 'glossary') void load()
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
        <UInput id="g-search" v-model="q" type="search" icon="i-lucide-search" class="w-full" :placeholder="$t('glossary.search')">
          <template v-if="q" #trailing>
            <UButton
              variant="ghost"
              color="neutral"
              size="xs"
              square
              icon="i-lucide-x"
              :aria-label="$t('ux.clearSearch')"
              @click="q = ''"
            />
          </template>
        </UInput>
      </div>
      <p class="small muted">{{ $t('glossary.count', terms.length) }}</p>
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
          </tr>
        </thead>
        <tbody>
          <tr v-for="t in terms" :key="t.id" :id="`term-${t.id}`">
            <td v-for="(l, i) in langs" :key="l" class="term" :class="{ first: i === 0 }" :lang="l" :data-lang="$t(`lang.${l}`)">
              {{ termIn(t, l) || '–' }}
            </td>
            <td class="def">
              <span v-html="renderInline(tx(t.definition, ctx.lang.value, ctx.primary.value), id)"></span>
              <UBadge v-if="typeof t.definition !== 'string' && !t.definition[ctx.lang.value]" variant="outline" size="sm" class="ms-1 uppercase">{{ ctx.primary.value }}</UBadge>
              <span v-if="t.lessons?.length || t.source" class="refs small">
                <RouterLink v-for="lid in t.lessons ?? []" :key="lid" :to="{ name: 'lesson', params: { id, lid } }"><Tx :t="lessonTitle(lid)" no-tag /></RouterLink>
                <a v-if="t.source && sourceHref(t.source)" :href="sourceHref(t.source)!" target="_blank" rel="noopener" class="src">{{ t.source }}</a>
                <span v-else-if="t.source" class="src">{{ t.source }}</span>
              </span>
            </td>
          </tr>
        </tbody>
      </table>
    </div>
  </div>
</template>

<style scoped>
.g-head { display: flex; align-items: center; gap: 16px; justify-content: space-between; flex-wrap: wrap; margin-bottom: 14px; }
.search { position: relative; flex: 1; max-width: 420px; min-width: 200px; }
.gl th { padding: 0 10px 8px; }
.gl tbody tr { transition: background-color var(--t-fast); }
.gl tbody tr:hover { background: color-mix(in srgb, var(--surface-2) 60%, transparent); }
.gl td { padding: 13px 10px; border-top: 1px solid var(--rule); vertical-align: top; text-align: left; }
.term { font: 400 1.05rem/1.35 var(--serif); white-space: nowrap; }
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
tr:target { background: var(--primary-soft); }
/* Phone: each term becomes a card (terms side by side with their
   language, then the definition), so nothing scrolls sideways. */
@media (max-width: 640px) {
  .gl thead { display: none; }
  .gl, .gl tbody { display: block; }
  .gl tr { display: flex; flex-wrap: wrap; gap: 2px 18px; padding: 14px 2px; border-top: 1px solid var(--rule); }
  .gl td { display: block; padding: 0; border: 0; }
  .term { white-space: normal; }
  .term::before { content: attr(data-lang); display: block; font: 500 11px/1.4 var(--sans); color: var(--muted); }
  .def { flex-basis: 100%; min-width: 0; margin-top: 6px; }
  .refs a { padding: 6px 0; }
}
</style>
