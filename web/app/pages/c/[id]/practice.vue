<script setup lang="ts">
definePageMeta({ name: 'practice', tab: true })
// Port of the v1 exam dashboard (_exam/app/app.js courseView) plus weak
// concepts with re-teach / more questions, live grading state and language choice.
import { computed, onMounted, reactive, ref } from 'vue'
import { useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import JobButton from '~/components/JobButton.vue'
import { canStart, canStudy } from '~/stores/app'
import ReviewInsight from '~/components/exam/ReviewInsight.vue'
import Tx from '~/components/Tx.vue'
import Disclosure from '~/components/ui/Disclosure.vue'
import CarrelSegmented from '~/components/ui/CarrelSegmented.vue'
import { api, ApiError } from '~/api/client'
import type { AttemptLang, AttemptSummary, Confidence, ExamSummary, Job } from '~/api/types'
import { useCourse } from '~/stores/course'
import { useDataCacheStore } from '~/stores/cache'
import { findActiveJob, findJob, onChanged, startJob, trackJob } from '~/stores/jobs'
import { reportError, toast } from '~/stores/toasts'
import { confirmDependents, confirmDialog } from '~/stores/confirm'
import { download } from '~/lib/storage'
import { fmtDate, fmtNumber, fmtPct } from '~/lib/format'

const { t } = useI18n()
const router = useRouter()
const ctx = useCourse()
const cache = useDataCacheStore()
const id = computed(() => ctx.id.value)
const course = computed(() => ctx.course.value!)

const s = ref<ExamSummary | null>(cache.peek<ExamSummary>(`course:${id.value}:examSummary`))
const error = ref<string | null>(null)
const creating = ref(false)
const sprinting = ref(false)

async function load(force = false) {
  const key = `course:${id.value}:examSummary`
  try {
    s.value = await cache.swr(key, () => api.examSummary(id.value), { force }, (next) => {
      s.value = next
    })
    error.value = null
  } catch (e) {
    if (!s.value) error.value = e instanceof Error ? e.message : String(e)
  }
}
onMounted(() => void load(false))
onChanged((e) => {
  if (e.course === id.value && (e.what === 'exam' || e.what === 'course')) void load(true)
})

const form = reactive({
  count: 8,
  minutes: null as number | null,
  mode: 'screen' as 'screen' | 'paper',
  topics: [] as string[],
  lang: (ctx.contentLang.value as AttemptLang) ?? 'en',
  init: false,
})
const topicsSel = computed({
  get: () => (form.init ? form.topics : (s.value?.topics.map((x) => x.id) ?? [])),
  set: (v: string[]) => {
    form.topics = v
    form.init = true
  },
})

const pending = computed(() => s.value?.attempts.filter((a) => a.status === 'submitted') ?? [])
const open = computed(() => s.value?.attempts.find((a) => a.status === 'in_progress'))
const abandoning = ref(false)
async function abandonOpen(aid: string) {
  abandoning.value = true
  try {
    await api.abandonAttempt(id.value, aid)
    await load(true)
  } catch (e) {
    reportError(e)
  } finally {
    abandoning.value = false
  }
}
const bankBuild = findJob('bank.build', id.value)
const bankExtend = findJob('bank.extend', id.value)

const gradeJob = (aid: string): Job | undefined =>
  findActiveJob('exam.grade', id.value, (j) => j.params?.attempt === aid)

async function grade(aid: string) {
  try {
    trackJob(await api.grade(id.value, aid))
  } catch (e) {
    reportError(e)
  }
}

async function createExam() {
  creating.value = true
  try {
    const a = await api.createAttempt(id.value, {
      count: Number(form.count) || 8,
      minutes: Number(form.minutes) || undefined,
      mode: form.mode,
      topics: topicsSel.value,
      kind: 'exam',
      lang: ctx.bilingual.value ? form.lang : undefined,
    })
    await router.push({ name: 'attempt', params: { id: id.value, aid: a.id } })
  } catch (e) {
    reportError(e, t('practice.createFailed'))
  } finally {
    creating.value = false
  }
}

async function startSprint() {
  sprinting.value = true
  try {
    const a = await api.createAttempt(id.value, {
      kind: 'sprint',
      count: 5,
      minutes: 5,
      mode: 'screen',
      lang: ctx.bilingual.value ? form.lang : undefined,
    })
    await router.push({ name: 'attempt', params: { id: id.value, aid: a.id } })
  } catch (e) {
    reportError(e, t('practice.createFailed'))
  } finally {
    sprinting.value = false
  }
}

const lessonTitle = (lid: string) => {
  for (const m of course.value.syllabus?.modules ?? []) {
    const l = m.lessons.find((x) => x.id === lid)
    if (l) return l.title
  }
  return lid
}
const reteachJob = (cid: string) =>
  findActiveJob('lesson.create', id.value, (j) => Array.isArray(j.params?.focus_concepts) && (j.params.focus_concepts as string[]).includes(cid))
const moreJob = (cid: string) =>
  findActiveJob('bank.extend', id.value, (j) => Array.isArray(j.params?.concepts) && (j.params.concepts as string[]).includes(cid))

const CONF: Confidence[] = ['sure', 'unsure', 'guess']
type BadgeColor = 'success' | 'warning' | 'neutral'
const statusTag = (a: AttemptSummary): [BadgeColor, string] =>
  a.status === 'graded'
    ? ['success', t('practice.status.graded')]
    : a.status === 'submitted'
      ? ['warning', t('practice.status.submitted')]
      : ['neutral', t('practice.status.in_progress')]

const modeTab = computed<string | number>({
  get: () => form.mode,
  set: (v) => (form.mode = v as typeof form.mode),
})
const modeItems = computed(() => [
  { label: t('practice.onScreen'), value: 'screen' },
  { label: t('practice.onPaper'), value: 'paper', icon: 'i-lucide-printer' },
])
const langItems = computed(() =>
  (['fr', 'en', 'both'] as const).map((l) => ({ label: l === 'both' ? t('lang.both') : l.toUpperCase(), value: l })),
)
const langTab = computed<string | number>({
  get: () => form.lang,
  set: (v) => (form.lang = v as AttemptLang),
})
function toggleTopic(id: string, on: boolean | 'indeterminate') {
  const cur = new Set(topicsSel.value)
  if (on === true) cur.add(id)
  else cur.delete(id)
  topicsSel.value = [...cur]
}

async function exportData() {
  try {
    const data = await api.examExport(id.value)
    download(`${id.value}-exam-export-${new Date().toISOString().slice(0, 10)}.json`, data)
  } catch (e) {
    reportError(e)
  }
}
async function importData(ev: Event) {
  const input = ev.target as HTMLInputElement
  const file = input.files?.[0]
  if (!file) return
  try {
    const r = await api.examImport(id.value, JSON.parse(await file.text()))
    toast({ kind: 'ok', title: t('practice.imported', r.added) })
    await load()
  } catch (e) {
    reportError(e, t('practice.importFailed'))
  } finally {
    input.value = ''
  }
}

async function removeAttempt(a: AttemptSummary) {
  if (!s.value) return
  const label = `${t(`exam.kind.${a.kind}`)} (${fmtDate(a.created)})`
  const ok = await confirmDialog({ title: t('lifecycle.deleteAttempt'), description: label, confirmLabel: t('lifecycle.delete'), danger: true })
  if (!ok) return
  const prev = [...s.value.attempts]
  s.value.attempts = s.value.attempts.filter((x) => x.id !== a.id)
  try {
    let res
    try {
      res = await api.deleteAttempt(id.value, a.id, false)
    } catch (e) {
      if (e instanceof ApiError && e.code === 'HAS_DEPENDENTS' && e.dependents?.length) {
        if (s.value) s.value.attempts = prev
        if (!(await confirmDependents(label, e))) return
        res = await api.deleteAttempt(id.value, a.id, true)
      } else {
        throw e
      }
    }
    await load()
    if (!res.already_deleted) toast({ kind: 'ok', title: t('lifecycle.deletedToast', { label }) })
  } catch (e) {
    if (s.value) s.value.attempts = prev
    reportError(e)
  }
}
</script>

<template>
  <div class="practice">
    <UAlert v-if="error" color="error" icon="i-lucide-circle-alert" class="my-3.5" role="alert" :description="error" />

    <template v-if="s">
      <!-- stats -->
      <ReviewInsight :summary="s" class="mb-6" />

      <!-- banners -->
      <UAlert v-if="open" color="info" icon="i-lucide-info" orientation="horizontal" class="my-3.5" :description="$t('practice.inProgress')">
        <template #actions>
          <UButton size="xs" color="primary" variant="solid" :to="{ name: 'attempt', params: { id, aid: open.id } }">{{ $t('practice.resume') }}</UButton>
          <UButton v-if="canStudy()" size="xs" color="neutral" variant="ghost" :loading="abandoning" @click="abandonOpen(open.id)">{{ $t('practice.abandon') }}</UButton>
        </template>
      </UAlert>
      <UAlert v-for="a in pending" :key="a.id" color="warning" icon="i-lucide-hourglass" orientation="horizontal" class="my-3.5">
        <template #description>
          {{ $t('practice.waiting', { date: fmtDate(a.created) }) }}
          <RouterLink :to="{ name: 'attempt', params: { id, aid: a.id } }">{{ $t('practice.openReview') }}</RouterLink>
        </template>
        <template #actions>
          <JobButton :job="gradeJob(a.id)" :label="$t('exam.gradeNow')" :running-label="$t('exam.grading')" variant="small" @start="grade(a.id)" />
        </template>
      </UAlert>

      <!-- empty bank -->
      <UEmpty v-if="!s.total" icon="i-lucide-circle-help" :title="$t('practice.emptyTitle')" :description="$t('practice.emptyBody')">
        <template v-if="canStart('bank.build')" #actions>
          <JobButton :job="bankBuild" :label="$t('practice.buildBank')" :running-label="$t('practice.building')" variant="primary" icon="sparkle" @start="startJob('bank.build', id, ctx.withAttach())" />
        </template>
      </UEmpty>

      <div v-else class="cols">
        <!-- new exam -->
        <section v-if="canStudy()" class="new-exam" aria-labelledby="new-h">
          <h2 id="new-h" class="h">{{ $t('practice.newExam') }}</h2>
          <div v-if="(s.closed_concepts ?? 0) > 0" class="sprint">
            <div class="sprint-top">
              <b>{{ $t('practice.sprint.title') }}</b>
            </div>
            <p class="small muted">{{ $t('practice.sprint.hint') }}</p>
            <div class="row">
              <UButton color="primary" variant="solid" size="xs" icon="i-lucide-zap" :loading="sprinting" @click="startSprint">
                {{ $t('practice.sprint.start') }}
              </UButton>
              <UButton
                :to="{ name: 'glossary', params: { id }, query: { drill: '1' } }"
                variant="ghost"
                size="xs"
                icon="i-lucide-book-a"
              >
                {{ $t('practice.sprint.glossaryBtn') }}
              </UButton>
            </div>
          </div>
          <form class="sheet form" @submit.prevent="createExam">
            <div class="row fields">
              <label class="field">
                <span class="label">{{ $t('practice.questions') }}</span>
                <UInputNumber v-model="form.count" :min="1" :max="40" class="w-full" />
              </label>
              <label class="field">
                <span class="label">{{ $t('practice.minutes') }}</span>
                <UInputNumber v-model="form.minutes" :min="1" :max="240" class="w-full" :placeholder="$t('practice.auto')" />
              </label>
            </div>
            <fieldset class="field">
              <legend class="label">{{ $t('practice.where') }}</legend>
              <CarrelSegmented
                :model-value="String(modeTab)"
                :items="modeItems"
                size="xs"
                :aria-label="$t('practice.where')"
                @update:model-value="modeTab = $event"
              />
            </fieldset>
            <fieldset v-if="ctx.bilingual.value" class="field">
              <legend class="label">{{ $t('practice.language') }}</legend>
              <CarrelSegmented
                :model-value="String(langTab)"
                :items="langItems"
                size="xs"
                :aria-label="$t('practice.language')"
                @update:model-value="langTab = $event"
              />
            </fieldset>
            <fieldset class="field">
              <div class="topic-head">
                <legend class="label">{{ $t('practice.topics') }}</legend>
                <div v-if="s.topics.length > 1" class="topic-acts">
                  <UButton
                    type="button"
                    size="xs"
                    variant="link"
                    class="px-0"
                    @click="topicsSel = s.topics.map((x) => x.id)"
                  >
                    {{ $t('ux.selectAll') }}
                  </UButton>
                  <span class="muted">·</span>
                  <UButton
                    type="button"
                    size="xs"
                    variant="link"
                    class="px-0"
                    @click="topicsSel = []"
                  >
                    {{ $t('ux.selectNone') }}
                  </UButton>
                </div>
              </div>
              <div class="checks col">
                <UCheckbox
                  v-for="tp in s.topics"
                  :key="tp.id"
                  :model-value="topicsSel.includes(tp.id)"
                  @update:model-value="toggleTopic(tp.id, $event)"
                >
                  <template #label><Tx :t="tp.title" /></template>
                </UCheckbox>
              </div>
            </fieldset>
            <p class="small muted">{{ $t('practice.selectionNote') }}</p>
            <UButton type="submit" size="md" color="primary" variant="solid" :loading="creating" :disabled="!topicsSel.length">
              {{ $t('practice.create') }}
            </UButton>
          </form>
        </section>

        <!-- weak concepts -->
        <section class="weak" aria-labelledby="weak-h">
          <h2 id="weak-h" class="h">{{ $t('practice.weak') }}</h2>
          <p v-if="!course.weak_concepts.length" class="muted small">{{ $t('practice.noWeak') }}</p>
          <ul class="weak-list">
            <li v-for="w in course.weak_concepts" :key="w.id">
              <div class="w-top">
                <span class="w-title serif"><Tx :t="w.title" /></span>
                <UBadge v-if="w.confident_error" color="error">{{ $t('practice.confidentError') }}</UBadge>
              </div>
              <p class="small muted w-meta">
                {{ $t('practice.box', { box: w.box }) }} · {{ $t('practice.lapses', w.lapses) }}
                <template v-if="w.lessons.length">
                  ·
                  <template v-for="(lid, i) in w.lessons" :key="lid">
                    <RouterLink :to="{ name: 'lesson', params: { id, lid } }"><Tx :t="lessonTitle(lid)" no-tag /></RouterLink><template v-if="i < w.lessons.length - 1">, </template>
                  </template>
                </template>
              </p>
              <div class="row">
                <JobButton v-if="canStart('lesson.create')" :job="reteachJob(w.id)" :label="$t('practice.reteach')" :running-label="$t('learn.writing')" variant="small" icon="book" @start="startJob('lesson.create', id, ctx.withAttach({ focus_concepts: [w.id] }))" />
                <JobButton v-if="canStart('bank.extend')" :job="moreJob(w.id) ?? bankExtend" :label="$t('practice.more')" :running-label="$t('practice.writingQuestions')" variant="small quiet" icon="plus" @start="startJob('bank.extend', id, { concepts: [w.id] })" />
              </div>
            </li>
          </ul>
        </section>
      </div>

      <template v-if="s.total">
        <!-- mastery -->
        <div class="section-head"><h2>{{ $t('practice.mastery') }}</h2></div>
        <div class="table-scroll">
          <table class="data-table">
            <thead>
              <tr>
                <th>{{ $t('practice.topic') }}</th>
                <th>{{ $t('practice.masteryCol') }}</th>
                <th class="num text-right">{{ $t('practice.tested') }}</th>
                <th class="num text-right">{{ $t('practice.dueCol') }}</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="tp in s.topics" :key="tp.id">
                <td><Tx :t="tp.title" /></td>
                <td><UProgress :model-value="Math.round(tp.mastery * 100)" size="sm" class="min-w-20" :aria-label="fmtPct(tp.mastery)" :ui="{ indicator: 'bg-(--course-deco)' }" /></td>
                <td class="num text-right">{{ tp.seen }}/{{ tp.concepts }}</td>
                <td class="num text-right">{{ tp.due }}</td>
              </tr>
            </tbody>
          </table>
        </div>
        <Disclosure class="concepts" tone="primary" :label="$t('practice.conceptsTable', s.concepts.length)">
          <div class="table-scroll">
            <table class="data-table">
              <thead>
                <tr>
                  <th>{{ $t('practice.concept') }}</th>
                  <th class="num text-right">{{ $t('practice.boxCol') }}</th>
                  <th>{{ $t('practice.dueCol') }}</th>
                  <th class="num text-right">{{ $t('practice.last') }}</th>
                  <th class="num text-right">{{ $t('practice.lapsesCol') }}</th>
                  <th></th>
                </tr>
              </thead>
              <tbody>
                <tr v-for="c in s.concepts" :key="c.id">
                  <td class="align-top">
                    <Tx :t="c.title" />
                    <template v-if="c.lessons?.length">
                      <br /><RouterLink v-for="lid in c.lessons" :key="lid" class="small" :to="{ name: 'lesson', params: { id, lid } }"><Tx :t="lessonTitle(lid)" no-tag /></RouterLink>
                    </template>
                  </td>
                  <td class="num text-right align-top">{{ c.box ?? '–' }}</td>
                  <td class="nowrap align-top">{{ c.due ? fmtDate(c.due, 'date') : $t('practice.newConcept') }}</td>
                  <td class="num text-right align-top">{{ c.last_r == null ? '–' : fmtPct(c.last_r) }}</td>
                  <td class="num text-right align-top">{{ c.lapses ?? 0 }}</td>
                  <td class="align-top"><UBadge v-if="c.confident_error" color="error">{{ $t('practice.confidentError') }}</UBadge></td>
                </tr>
              </tbody>
            </table>
          </div>
        </Disclosure>

        <!-- calibration -->
        <div class="section-head"><h2>{{ $t('practice.calibration') }}</h2></div>
        <p class="small muted measure">{{ $t('practice.calibrationHint') }}</p>
        <div class="calib">
          <div v-for="k in CONF" :key="k" class="cal">
            <p class="mb-2 text-sm font-medium text-muted">{{ $t(`confidence.${k}`) }}</p>
            <p class="cal-v num">{{ s.calibration[k] ? fmtPct(s.calibration[k]!.mean) : '–' }}</p>
            <div class="cal-bar" aria-hidden="true"><i :style="{ width: (s.calibration[k]?.mean ?? 0) * 100 + '%' }"></i><b :style="{ left: k === 'sure' ? '80%' : k === 'guess' ? '70%' : '50%' }"></b></div>
            <p class="small muted">{{ $t('practice.answers', s.calibration[k]?.n ?? 0) }}</p>
            <UBadge v-if="k === 'sure' && s.calibration.sure && s.calibration.sure.mean < 0.8" color="error">{{ $t('practice.overconfident') }}</UBadge>
            <UBadge v-if="k === 'guess' && s.calibration.guess && s.calibration.guess.mean > 0.7" color="warning">{{ $t('practice.underconfident') }}</UBadge>
          </div>
        </div>

        <!-- history -->
        <div class="section-head"><h2>{{ $t('practice.history') }}</h2></div>
        <p v-if="!s.attempts.length" class="muted">{{ $t('practice.noHistory') }}</p>
        <div v-else class="table-scroll">
          <table class="data-table">
            <thead>
              <tr>
                <th>{{ $t('practice.date') }}</th>
                <th>{{ $t('practice.kind') }}</th>
                <th class="num text-right">{{ $t('practice.items') }}</th>
                <th class="num text-right">{{ $t('practice.time') }}</th>
                <th class="num text-right">{{ $t('practice.score') }}</th>
                <th>{{ $t('practice.statusCol') }}</th>
                <th class="w-10"><span class="sr-only">{{ $t('lifecycle.delete') }}</span></th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="a in s.attempts" :key="a.id">
                <td class="nowrap"><RouterLink :to="{ name: 'attempt', params: { id, aid: a.id } }">{{ fmtDate(a.created) }}</RouterLink></td>
                <td>{{ $t(`exam.kind.${a.kind}`) }}<span v-if="a.mode === 'paper'" class="muted"> · {{ $t('practice.paper') }}</span><UBadge v-if="a.lang" variant="outline" size="sm" class="ms-1.5 uppercase">{{ a.lang === 'both' ? 'FR|EN' : a.lang }}</UBadge></td>
                <td class="num text-right">{{ a.items }}</td>
                <td class="num nowrap text-right">{{ a.duration_min != null ? fmtNumber(a.duration_min, 1) : '–' }} / {{ a.limit_min }} min</td>
                <td class="num text-right">{{ a.score && a.status === 'graded' ? `${fmtNumber(a.score.on20, 1)}/20` : '–' }}</td>
                <td>
                  <UBadge :color="statusTag(a)[0]">{{ statusTag(a)[1] }}</UBadge>
                  <span v-if="gradeJob(a.id)" class="spin" style="margin-left: 6px; width: 11px; height: 11px; color: var(--primary)" :aria-label="$t('exam.grading')"></span>
                </td>
                <td class="text-right">
                  <UButton
                    variant="ghost"
                    color="neutral"
                    size="xs"
                    square
                    icon="i-lucide-trash-2"
                    :aria-label="$t('lifecycle.deleteAttempt')"
                    :title="$t('lifecycle.deleteAttempt')"
                    @click="removeAttempt(a)"
                  />
                </td>
              </tr>
            </tbody>
          </table>
        </div>
      </template>

      <!-- data (owner's export files) -->
      <template v-if="true">
        <div class="section-head"><h2>{{ $t('practice.data') }}</h2></div>
        <p class="small muted measure">{{ $t('practice.dataHint') }}</p>
        <div class="row">
          <UButton icon="i-lucide-download" @click="exportData">{{ $t('practice.export') }}</UButton>
          <UButton as="label" icon="i-lucide-upload">
            {{ $t('practice.import') }}
            <input type="file" accept=".json,application/json" class="sr-only" @change="importData" />
          </UButton>
          <JobButton v-if="s.total && canStart('bank.extend')" :job="bankExtend" :label="$t('practice.extendBank')" :running-label="$t('practice.writingQuestions')" variant="quiet" icon="plus" @start="startJob('bank.extend', id, {})" />
        </div>
      </template>
    </template>
    <div v-else-if="!error" class="space-y-4" aria-busy="true">
      <USkeleton class="h-24 w-full rounded-[10px]" />
      <div class="cols">
        <USkeleton class="h-64 w-full rounded-[10px]" />
        <USkeleton class="h-64 w-full rounded-[10px]" />
      </div>
    </div>
  </div>
</template>

<style scoped>
.cols { display: grid; gap: 28px; grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); align-items: start; margin-top: 10px; }
@media (max-width: 860px) { .cols { grid-template-columns: 1fr; } }
.h { font-size: 1.3rem; margin: 10px 0 12px; }
.sprint { display: grid; gap: 6px; padding: 16px 18px; margin-bottom: 14px; border: 1px solid color-mix(in srgb, var(--primary) 24%, var(--rule)); border-radius: 12px; background: linear-gradient(180deg, color-mix(in srgb, var(--primary) 3%, var(--surface)) 0%, var(--surface) 60%); box-shadow: var(--shadow-xs); }
.topic-head { display: flex; align-items: center; justify-content: space-between; gap: 8px; flex-wrap: wrap; margin-bottom: 6px; }
.topic-head .label { margin: 0; }
.topic-acts { display: inline-flex; align-items: center; gap: 6px; font-size: var(--fs-xs); }
.sprint-top { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
.sprint p { margin: 0; }
.sprint .row { flex-wrap: wrap; gap: 8px; }
.form { padding: 20px 22px; border-radius: 12px; }
.fields { flex-wrap: wrap; gap: 12px 18px; align-items: flex-start; }
.fields .field { flex: 1 1 130px; min-width: 0; margin-bottom: 14px; }
fieldset.field { border: 0; padding: 0; margin: 0 0 16px; }
.checks.col { flex-direction: column; gap: 8px; }
.weak-list { list-style: none; margin: 0; padding: 0; border-top: 1px solid var(--rule); }
.weak-list li { padding: 13px 10px; border-bottom: 1px solid var(--rule); border-radius: 8px; transition: background-color var(--t-fast) var(--ease); }
.weak-list li:hover { background: color-mix(in srgb, var(--surface-2) 65%, transparent); }
.w-top { display: flex; gap: 8px; align-items: baseline; justify-content: space-between; }
.w-title { font-size: 1.05rem; }
.w-meta { margin: 3px 0 8px; }
.concepts { margin-top: 14px; }
.measure { max-width: 70ch; }
.calib { display: grid; gap: 14px; grid-template-columns: repeat(auto-fit, minmax(min(100%, 180px), 1fr)); }
.cal { padding: 16px 18px; border: 1px solid var(--rule); border-radius: 12px; background: var(--surface); box-shadow: var(--shadow-xs); }
.cal-v { margin: 0; font: 600 1.5rem/1.1 var(--sans); letter-spacing: -0.02em; }
.cal-bar { position: relative; height: 6px; background: var(--surface-2); border-radius: 3px; margin: 10px 0 6px; }
.cal-bar i { display: block; height: 100%; background: var(--course-deco); border-radius: 3px; }
.cal-bar b { position: absolute; top: -3px; width: 1.5px; height: 12px; background: var(--ink-2); }
.cal p { margin-bottom: 4px; }
@media (max-width: 480px) { .form { padding: 16px; } .w-top { align-items: flex-start; flex-direction: column; } .fields { gap: 8px 12px; } }
@media (prefers-reduced-motion: reduce) { .weak-list li { transition: none; } }
</style>
