<script setup lang="ts">
import ButlerSpot from '~/components/ButlerSpot.vue'
import InlineText from '~/components/ui/InlineText.vue'
definePageMeta({ name: 'learn', tab: true })
import { computed, onMounted, reactive, ref } from 'vue'
import { useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import CarrelMarkdown from '~/components/CarrelMarkdown.vue'
import Icon from '~/components/Icon.vue'
import JobButton from '~/components/JobButton.vue'
import { canStart, canStudy, onDevice } from '~/stores/app'
import JobLog from '~/components/JobLog.vue'
import LoadingState from '~/components/ui/LoadingState.vue'
import Disclosure from '~/components/ui/Disclosure.vue'
import Tx from '~/components/Tx.vue'
import AttachPanel from '~/components/AttachPanel.vue'
import { api, ApiError } from '~/api/client'
import type { ExamSummary, LearningRecord, LessonStatus, SyllabusLesson } from '~/api/types'
import { reportError, toast } from '~/stores/toasts'
import { confirmDependents, confirmDialog } from '~/stores/confirm'
import { useCourse } from '~/stores/course'
import { useDataCacheStore } from '~/stores/cache'
import { findActiveJob, findJob, isActive, jobList, onChanged, startJob } from '~/stores/jobs'
import { fmtDate } from '~/lib/format'
import { tx } from '~/lib/text'

const { t } = useI18n()
const router = useRouter()
const ctx = useCourse()
const cache = useDataCacheStore()
const course = computed(() => ctx.course.value!)
const id = computed(() => ctx.id.value)

const modules = computed(() => course.value.syllabus?.modules ?? [])
const planJob = findJob('course.plan', id.value)
const lastPlanJob = findJob('course.plan', id.value, {}, false)
const replanOpen = ref(false)
const replanReason = ref('')
const topic = ref('')
const records = ref<LearningRecord[]>(cache.peek<LearningRecord[]>(`course:${id.value}:records`) ?? [])
const toggledMods = reactive<Record<string, boolean>>({})
const defaultOpenModId = computed(() => {
  const nid = next.value?.id
  if (nid) return modules.value.find((m) => m.lessons.some((l) => l.id === nid))?.id ?? ''
  return modules.value.find((m) => m.lessons.some((l) => l.status !== 'done'))?.id ?? modules.value[0]?.id ?? ''
})
const isModOpen = (m: Mod) => editingModId.value === m.id || (m.id in toggledMods ? toggledMods[m.id] : m.id === defaultOpenModId.value)
const toggleMod = (m: Mod) => { toggledMods[m.id] = !isModOpen(m) }

const next = computed(() => {
  const n = course.value.next_lesson
  if (!n) return null
  for (const m of modules.value) {
    const l = m.lessons.find((x) => x.id === n.id)
    if (l) return { ...l, module: m }
  }
  return { id: n.id, title: n.title, status: n.status, summary: undefined, concepts: [], langs: [], module: null }
})

const lessonJob = (lid: string) =>
  findActiveJob('lesson.create', id.value, (j) => j.params?.lesson === lid)
const topicJobs = computed(() =>
  jobList.value.filter((j) => j.type === 'lesson.create' && j.course === id.value && isActive(j) && !j.params?.lesson),
)

async function createLesson(lid: string) {
  await startJob('lesson.create', id.value, ctx.withAttach({ lesson: lid }))
}
async function addTopic() {
  const tp = topic.value.trim()
  if (!tp) return
  if (await startJob('lesson.create', id.value, ctx.withAttach({ topic: tp }))) topic.value = ''
}
async function plan() {
  replanOpen.value = true
}
async function submitReplan() {
  const p: Record<string, unknown> = {}
  const why = replanReason.value.trim()
  if (why) p.instructions = why
  if (await startJob('course.plan', id.value, ctx.withAttach(p))) {
    replanReason.value = ''
    replanOpen.value = false
  }
}
function open(l: SyllabusLesson) {
  void router.push({ name: 'lesson', params: { id: id.value, lid: l.id } })
}

// ------------------------------------------------ skipped parts
// The learner can skip lessons (one, or a whole module): Carrel does not
// write them, and a placement test on the module checks those concepts
// instead, with questions written from the course files.
type Mod = (typeof modules.value)[number]
async function setSkipped(ids: string[], skip: boolean, askConfirm = false) {
  if (!ids.length) return
  if (skip && askConfirm) {
    const ok = await confirmDialog({
      title: t('ux.confirmSkipPart'),
      confirmLabel: t('ux.skip'),
    })
    if (!ok) return
  }
  try {
    await api.setSkipped(id.value, ids, skip)
    if (skip) {
      toast({
        kind: 'info',
        title: t('learn.skippedInfo', ids.length),
        link: {
          label: t('ux.undo'),
          action: () => void setSkipped(ids, false),
        },
      })
    }
  } catch (e) {
    reportError(e)
  }
}
const skippable = (m: Mod) => m.lessons.filter((l) => l.status !== 'done')
const skippedIn = (m: Mod) => m.lessons.filter((l) => l.skipped)
const allSkipped = (m: Mod) => skippable(m).length > 0 && skippable(m).every((l) => l.skipped)

// Daily study target: derived from the course card, no extra request.
const dt = computed(() => course.value.daily_target)
const sprinting = ref(false)
type BadgeColor = 'success' | 'warning' | 'neutral'
const paceBadge = computed<BadgeColor>(() => {
  const s = dt.value?.status
  if (s === 'on_track' || s === 'complete') return 'success'
  if (s === 'tight' || s === 'exam_day') return 'warning'
  return 'neutral'
})
const dtCountdown = computed(() => {
  const d = dt.value
  if (!d) return ''
  return d.days_left < 0
    ? t('pacing.examPast', { date: fmtDate(d.exam_date, 'date') })
    : t('pacing.daysLeft', d.days_left)
})
const dtPlan = computed(() => {
  const d = dt.value
  if (!d) return ''
  const parts: string[] = []
  if (d.lessons_today > 0) parts.push(t('pacing.todayLessons', d.lessons_today))
  if (d.reviews_today > 0) parts.push(t('pacing.todayReviews', d.reviews_today))
  return t('pacing.todayPlan', { plan: parts.join(' + '), min: d.minutes_today })
})
async function startSprint() {
  sprinting.value = true
  try {
    const a = await api.createAttempt(id.value, { kind: 'sprint', count: 5, minutes: 5, mode: 'screen' })
    await router.push({ name: 'attempt', params: { id: id.value, aid: a.id } })
  } catch (e) {
    reportError(e, t('practice.createFailed'))
  } finally {
    sprinting.value = false
  }
}

const summary = ref<ExamSummary | null>(cache.peek<ExamSummary>(`course:${id.value}:examSummary`))
async function loadSummary(force = false) {
  const key = `course:${id.value}:examSummary`
  try {
    summary.value = await cache.swr(key, () => api.examSummary(id.value), { force }, (next) => {
      summary.value = next
    })
  } catch {
    if (!summary.value) summary.value = null
  }
}
onMounted(() => void loadSummary(false))
onChanged((e) => {
  if (e.course === id.value && (e.what === 'exam' || e.what === 'syllabus')) void loadSummary(true)
})
/** The module's concepts that the exam bank has no questions for yet. */
function missingConcepts(m: Mod) {
  const have = new Set((summary.value?.concepts ?? []).filter((c) => c.variants > 0).map((c) => c.id))
  const want = new Set(m.lessons.flatMap((l) => l.concepts))
  return [...want].filter((c) => !have.has(c))
}
const conceptCount = (m: Mod) => new Set(m.lessons.flatMap((l) => l.concepts)).size
const bankJob = (m: Mod) =>
  findActiveJob('bank.build', id.value, (j) => j.params?.module === m.id)
async function prepareTest(m: Mod) {
  await startJob('bank.build', id.value, ctx.withAttach({ module: m.id }))
}
const testing = ref('')
async function takeTest(m: Mod) {
  testing.value = m.id
  try {
    // Thorough: every concept of the part once (up to 20 questions).
    const a = await api.createAttempt(id.value, {
      count: Math.min(Math.max(conceptCount(m), 1), 20),
      mode: 'screen',
      topics: [m.id],
      kind: 'exam',
    })
    await router.push({ name: 'attempt', params: { id: id.value, aid: a.id } })
  } catch (e) {
    reportError(e, t('practice.createFailed'))
  } finally {
    testing.value = ''
  }
}

const statusLabel = (s: LessonStatus) => t(`lessonStatus.${s}`)
const doneCount = (ls: SyllabusLesson[]) => ls.filter((l) => l.status === 'done').length

async function loadRecords(force = false) {
  const key = `course:${id.value}:records`
  try {
    records.value = await cache.swr(key, () => api.records(id.value), { force }, (next) => {
      records.value = next
    })
  } catch {
    if (!records.value.length) records.value = []
  }
}
onMounted(() => void loadRecords(false))
onChanged((e) => {
  if (e.course === id.value && e.what === 'course') void loadRecords(true)
})
const recordTitle = (title: string) => title.replace(/^\d{4}\s+/, '')
const numbered = computed(() => {
  const map = new Map<string, number>()
  for (const m of modules.value) for (const l of m.lessons) map.set(l.id, map.size + 1)
  return map
})

function moduleMenuItems(m: Mod) {
  const group: { label: string; icon: string; color?: 'error'; onSelect: () => void }[] = []
  if (canStart('lesson.create') && skippable(m).length && !allSkipped(m)) {
    group.push({
      label: t('learn.skipPart'),
      icon: 'i-lucide-skip-forward',
      onSelect: () => void setSkipped(skippable(m).filter((l) => !l.skipped).map((l) => l.id), true, true),
    })
  }
  if (!onDevice()) {
    group.push({
      label: t('lifecycle.rename'),
      icon: 'i-lucide-pencil',
      onSelect: () => startRenameModule(m),
    })
    group.push({
      label: t('lifecycle.delete'),
      icon: 'i-lucide-trash-2',
      color: 'error',
      onSelect: () => void removeModule(m),
    })
  }
  return group.length ? [group] : []
}

function lessonMenuItems(m: Mod, l: SyllabusLesson) {
  const group: { label: string; icon: string; color?: 'error'; onSelect: () => void }[] = []
  if (canStart('lesson.create') && (l.status === 'planned' || l.skipped)) {
    group.push({
      label: l.skipped ? t('learn.unskip') : t('learn.skip'),
      icon: l.skipped ? 'i-lucide-undo-2' : 'i-lucide-skip-forward',
      onSelect: () => void setSkipped([l.id], !l.skipped),
    })
  }
  if (!onDevice()) {
    group.push({
      label: t('lifecycle.deleteLesson'),
      icon: 'i-lucide-trash-2',
      color: 'error',
      onSelect: () => void removeLesson(m, l),
    })
  }
  return group.length ? [group] : []
}

// ------------------------------------------------ direct CRUD (lessons, modules, records)
const showNewLesson = ref(false)
const creatingLesson = ref(false)
const newLessonForm = reactive({ title: '', module: '', markdown: '' })
const moduleOptions = computed(() =>
  modules.value.map((m) => ({
    label: tx(m.title, ctx.lang.value, ctx.primary.value),
    value: m.id,
  })),
)

async function submitNewLesson() {
  const title = newLessonForm.title.trim()
  if (!title) return
  creatingLesson.value = true
  try {
    const created = await api.createLesson(id.value, {
      title,
      module: newLessonForm.module || modules.value[0]?.id || undefined,
      markdown: newLessonForm.markdown || `# ${title}\n`,
      lang: ctx.lang.value,
    })
    newLessonForm.title = ''
    newLessonForm.markdown = ''
    showNewLesson.value = false
    await ctx.reload()
    toast({ kind: 'ok', title: t('lifecycle.lessonSaved') })
    await router.push({ name: 'lesson', params: { id: id.value, lid: created.meta.id } })
  } catch (e) {
    reportError(e)
  } finally {
    creatingLesson.value = false
  }
}

const editingModId = ref('')
const modTitleDraft = ref('')
const savingMod = ref(false)
function startRenameModule(m: Mod) {
  editingModId.value = m.id
  modTitleDraft.value = tx(m.title, ctx.lang.value, ctx.primary.value)
}
async function saveModuleRename(m: Mod) {
  const title = modTitleDraft.value.trim()
  if (!title) return
  savingMod.value = true
  try {
    const nextTitle = typeof m.title === 'string' ? title : { ...m.title, [ctx.lang.value]: title }
    const updated = await api.updateModule(id.value, m.id, { title: nextTitle })
    ctx.course.value = updated
    editingModId.value = ''
  } catch (e) {
    reportError(e)
  } finally {
    savingMod.value = false
  }
}

async function removeModule(m: Mod) {
  const label = tx(m.title, ctx.lang.value, ctx.primary.value) || m.id
  const ok = await confirmDialog({ title: t('lifecycle.delete'), description: label, confirmLabel: t('lifecycle.delete'), danger: true })
  if (!ok) return
  const prevMods = ctx.course.value?.syllabus?.modules ? [...ctx.course.value.syllabus.modules] : null
  if (ctx.course.value?.syllabus) {
    ctx.course.value.syllabus.modules = ctx.course.value.syllabus.modules.filter((x) => x.id !== m.id)
  }
  try {
    let res
    try {
      res = await api.deleteModule(id.value, m.id, false)
    } catch (e) {
      if (e instanceof ApiError && e.code === 'HAS_DEPENDENTS' && e.dependents?.length) {
        if (ctx.course.value?.syllabus && prevMods) ctx.course.value.syllabus.modules = prevMods
        if (!(await confirmDependents(label, e))) return
        res = await api.deleteModule(id.value, m.id, true)
      } else {
        throw e
      }
    }
    await ctx.reload()
    if (!res.already_deleted) toast({ kind: 'ok', title: t('lifecycle.deletedToast', { label }) })
  } catch (e) {
    if (ctx.course.value?.syllabus && prevMods) ctx.course.value.syllabus.modules = prevMods
    reportError(e)
  }
}

async function removeLesson(m: Mod, l: SyllabusLesson) {
  const label = tx(l.title, ctx.lang.value, ctx.primary.value) || l.id
  const ok = await confirmDialog({ title: t('lifecycle.deleteLesson'), description: label, confirmLabel: t('lifecycle.delete'), danger: true })
  if (!ok) return
  const prev = [...m.lessons]
  m.lessons = m.lessons.filter((x) => x.id !== l.id)
  try {
    let res
    try {
      res = await api.deleteLesson(id.value, l.id, false)
    } catch (e) {
      if (e instanceof ApiError && e.code === 'HAS_DEPENDENTS' && e.dependents?.length) {
        m.lessons = prev
        if (!(await confirmDependents(label, e))) return
        res = await api.deleteLesson(id.value, l.id, true)
      } else {
        throw e
      }
    }
    await ctx.reload()
    if (!res.already_deleted) toast({ kind: 'ok', title: t('lifecycle.deletedToast', { label }) })
  } catch (e) {
    m.lessons = prev
    reportError(e)
  }
}

const showNewRecord = ref(false)
const savingRecord = ref(false)
const editingRecordId = ref('')
const recordForm = reactive({ title: '', markdown: '' })

function openNewRecord() {
  editingRecordId.value = ''
  recordForm.title = ''
  recordForm.markdown = ''
  showNewRecord.value = true
}
function openEditRecord(r: LearningRecord) {
  editingRecordId.value = r.id
  recordForm.title = r.title
  recordForm.markdown = r.markdown
  showNewRecord.value = true
}
async function saveRecord() {
  if (!recordForm.markdown.trim()) return
  savingRecord.value = true
  try {
    if (editingRecordId.value) {
      const updated = await api.updateRecord(id.value, editingRecordId.value, {
        title: recordForm.title.trim() || undefined,
        markdown: recordForm.markdown,
      })
      const idx = records.value.findIndex((r) => r.id === updated.id)
      if (idx >= 0) records.value[idx] = updated
    } else {
      const created = await api.createRecord(id.value, {
        title: recordForm.title.trim() || undefined,
        markdown: recordForm.markdown,
      })
      records.value = [created, ...records.value]
    }
    showNewRecord.value = false
    editingRecordId.value = ''
  } catch (e) {
    reportError(e)
  } finally {
    savingRecord.value = false
  }
}
async function removeRecord(r: LearningRecord) {
  const label = r.title || r.id
  const ok = await confirmDialog({ title: t('lifecycle.delete'), description: label, confirmLabel: t('lifecycle.delete'), danger: true })
  if (!ok) return
  const prev = [...records.value]
  records.value = records.value.filter((x) => x.id !== r.id)
  try {
    const res = await api.deleteRecord(id.value, r.id)
    if (!res.already_deleted) toast({ kind: 'ok', title: t('lifecycle.deletedToast', { label }) })
  } catch (e) {
    records.value = prev
    reportError(e)
  }
}
</script>

<template>
  <div class="learn">
    <AttachPanel v-if="course.restricted || ctx.attach.value.length" />

    <!-- not planned yet -->
    <UEmpty v-if="!modules.length" as="section" :title="$t('learn.noPlanTitle')" :description="$t('learn.noPlanBody')">
      <template #leading><ButlerSpot act="greet" :job="planJob?.type" :size="128" icon="i-lucide-list-tree" /></template>
      <template #actions>
        <JobButton v-if="canStart('course.plan')" :job="planJob" :label="$t('learn.planNow')" :running-label="$t('learn.planning')" icon="sparkle" variant="primary big" @start="plan" />
        <UButton v-if="!onDevice()" variant="soft" icon="i-lucide-plus" @click="showNewLesson = !showNewLesson">{{ $t('lifecycle.newLesson') }}</UButton>
      </template>
      <template v-if="planJob || lastPlanJob?.status === 'failed'" #footer>
        <div v-if="planJob" class="plan-log"><JobLog :job="planJob" compact :tail="6" /></div>
        <p v-else class="small text-error"><InlineText :text="lastPlanJob!.error ?? ''" /></p>
      </template>
    </UEmpty>

    <form v-if="!modules.length && showNewLesson" class="sheet my-4 p-4 space-y-3" @submit.prevent="submitNewLesson">
      <label class="field">
        <span class="label">{{ $t('lifecycle.lessonTitle') }}</span>
        <UInput v-model="newLessonForm.title" class="w-full" :placeholder="$t('lifecycle.lessonTitlePh')" required />
      </label>
      <label class="field">
        <span class="label">{{ $t('lifecycle.lessonContent') }}</span>
        <UTextarea v-model="newLessonForm.markdown" :rows="6" class="w-full font-mono text-sm" />
      </label>
      <div class="row">
        <UButton type="submit" color="primary" size="sm" :loading="creatingLesson" :disabled="!newLessonForm.title.trim()">{{ $t('lifecycle.add') }}</UButton>
        <UButton type="button" variant="ghost" size="sm" @click="showNewLesson = false">{{ $t('lifecycle.cancel') }}</UButton>
      </div>
    </form>

    <template v-else>
      <!-- new material since the last plan -->
      <UAlert
        v-if="course.new_materials && canStart('course.plan')"
        color="primary"
        icon="i-lucide-sparkles"
        orientation="horizontal"
        class="mb-3.5"
        :title="$t('files.newTitle', course.new_materials)"
      >
        <template #actions>
          <UButton :to="{ name: 'sources', params: { id } }" variant="ghost" size="xs">{{ $t('tabs.sources') }}</UButton>
          <JobButton :job="planJob" :label="$t('files.updatePlan')" :running-label="$t('files.updating')" icon="refresh" variant="primary small" @start="startJob('course.plan', id, { update: true })" />
        </template>
      </UAlert>

      <!-- unified study hero: daily pacing + next lesson -->
      <section v-if="dt || next" class="next-card" :aria-label="next ? $t('learn.nextUp') : $t('pacing.title')">
        <div v-if="dt" class="pace-strip">
          <span v-if="dt.status !== 'past'" class="pace-state" :class="paceBadge">{{ $t(`pacing.badge.${dt.status}`) }}</span>
          <span class="small muted">
            {{ dtCountdown }} · {{ $t('pacing.lessonsLeft', dt.lessons_left) }} · {{ $t('pacing.dueToday', dt.due_today) }}
          </span>
          <span v-if="dt.status !== 'complete' && dt.status !== 'past'" class="small pace-target">{{ dtPlan }}</span>
          <span v-else-if="dt.status === 'complete'" class="small muted">{{ $t('pacing.complete') }}</span>
          <UButton v-if="dt.due_today > 0 && canStudy() && (summary?.closed_concepts ?? 0) > 0" size="xs" variant="outline" icon="i-lucide-zap" class="ms-auto" :loading="sprinting" @click="startSprint">{{ $t('pacing.startSprint') }}</UButton>
        </div>

        <div v-if="next" class="next-body" :class="{ 'has-pace': !!dt }">
          <div class="next-text">
            <h2 class="next-title serif"><Tx :t="next.title" /></h2>
            <p v-if="next.module" class="small muted mod"><Tx :t="next.module.title" /></p>
            <p v-if="next.summary" class="next-sum"><Tx :t="next.summary" /></p>
          </div>
          <div class="next-cta">
            <UButton v-if="next.status !== 'planned'" color="primary" variant="solid" size="lg" icon="i-lucide-book-open" :to="{ name: 'lesson', params: { id, lid: next.id } }">{{ next.status === 'reading' ? $t('learn.continue') : $t('learn.startReading') }}</UButton>
            <JobButton v-else-if="canStart('lesson.create')" :job="lessonJob(next.id)" :label="$t('learn.writeNext')" :running-label="$t('learn.writing')" icon="pen" variant="primary big" @start="createLesson(next.id)" />
            <p v-if="next.status === 'planned' && !lessonJob(next.id) && canStart('lesson.create')" class="small muted">{{ $t('learn.writeHint') }}</p>
          </div>
        </div>
        <div v-if="next && lessonJob(next.id)" class="next-log"><JobLog :job="lessonJob(next.id)!" compact :tail="4" /></div>
      </section>

      <!-- syllabus -->
      <section class="syllabus" aria-labelledby="syl-h">
        <div class="section-head">
          <h2 id="syl-h">{{ $t('learn.syllabus') }}</h2>
          <div class="row">
            <UButton v-if="!onDevice()" variant="ghost" size="xs" icon="i-lucide-plus" @click="showNewLesson = !showNewLesson">
              {{ $t('lifecycle.newLesson') }}
            </UButton>
            <JobButton v-if="canStart('course.plan')" :job="planJob" :label="$t('learn.replan')" :running-label="$t('learn.planning')" variant="quiet small" icon="refresh" @start="plan" />
          </div>
        </div>

        <UModal v-model:open="replanOpen" :title="$t('learn.replanTitle')" :description="$t('courseSettings.replanHint')">
          <template #body>
            <form class="space-y-4" @submit.prevent="submitReplan">
              <label class="field mb-0">
                <span class="label">{{ $t('learn.replanWhy') }}</span>
                <UTextarea
                  v-model="replanReason"
                  :rows="4"
                  class="w-full"
                  autofocus
                  :placeholder="$t('learn.replanPh')"
                />
                <span class="hint">{{ $t('learn.replanHint') }}</span>
              </label>
              <div class="row end">
                <UButton type="button" variant="ghost" color="neutral" @click="replanOpen = false">
                  {{ $t('common.cancel') }}
                </UButton>
                <UButton type="submit" color="primary" icon="i-lucide-refresh-cw">
                  {{ $t('learn.replanStart') }}
                </UButton>
              </div>
            </form>
          </template>
        </UModal>

        <form v-if="showNewLesson && !onDevice()" class="sheet mb-4 p-4 space-y-3" @submit.prevent="submitNewLesson">
          <div class="grid gap-3 sm:grid-cols-2">
            <label class="field">
              <span class="label">{{ $t('lifecycle.lessonTitle') }}</span>
              <UInput v-model="newLessonForm.title" class="w-full" :placeholder="$t('lifecycle.lessonTitlePh')" required />
            </label>
            <label v-if="moduleOptions.length" class="field">
              <span class="label">{{ $t('lifecycle.lessonModule') }}</span>
              <USelect v-model="newLessonForm.module" :items="moduleOptions" class="w-full" />
            </label>
          </div>
          <label class="field">
            <span class="label">{{ $t('lifecycle.lessonContent') }}</span>
            <UTextarea v-model="newLessonForm.markdown" :rows="5" class="w-full font-mono text-sm" />
          </label>
          <div class="row">
            <UButton type="submit" color="primary" size="sm" :loading="creatingLesson" :disabled="!newLessonForm.title.trim()">{{ $t('lifecycle.add') }}</UButton>
            <UButton type="button" variant="ghost" size="sm" @click="showNewLesson = false">{{ $t('lifecycle.cancel') }}</UButton>
          </div>
        </form>

        <div v-for="m in modules" :key="m.id" class="module">
          <header class="mod-head">
            <form v-if="editingModId === m.id" class="flex flex-1 items-center gap-2" @submit.prevent="saveModuleRename(m)">
              <UInput v-model="modTitleDraft" size="xs" class="flex-1 min-w-0" autofocus />
              <UButton type="submit" size="xs" color="primary" :loading="savingMod" :disabled="!modTitleDraft.trim()">{{ $t('lifecycle.save') }}</UButton>
              <UButton type="button" size="xs" variant="ghost" @click="editingModId = ''">{{ $t('lifecycle.cancel') }}</UButton>
            </form>
            <button v-else type="button" class="mod-toggle" :aria-expanded="isModOpen(m)" @click="toggleMod(m)">
              <UIcon name="i-lucide-chevron-right" class="mod-chev" :class="{ open: isModOpen(m) }" aria-hidden="true" />
              <h3><Tx :t="m.title" /></h3>
            </button>
            <template v-if="m.lessons.length">
              <UProgress :model-value="doneCount(m.lessons)" :max="m.lessons.length" size="sm" class="mod-bar" aria-hidden="true" :ui="{ indicator: 'bg-(--course-deco)' }" />
              <span class="small muted num">{{ $t('learn.moduleProgress', { done: doneCount(m.lessons), total: m.lessons.length }) }}</span>
            </template>
            <span v-else class="small muted">{{ $t('learn.moduleEmpty') }}</span>
            <UDropdownMenu v-if="editingModId !== m.id && moduleMenuItems(m).length" :items="moduleMenuItems(m)">
              <UButton class="row-hover-act" variant="ghost" color="neutral" size="xs" square icon="i-lucide-ellipsis" :aria-label="$t('common.more')" />
            </UDropdownMenu>
          </header>
          <template v-if="isModOpen(m)">
          <div v-if="skippedIn(m).length" class="skip-bar">
            <span class="grow small">{{ $t('learn.skippedInfo', skippedIn(m).length) }}</span>
            <template v-if="canStart('bank.build')">
              <JobButton v-if="missingConcepts(m).length" :job="bankJob(m)" :label="$t('learn.prepareTest')" :running-label="$t('learn.preparingTest')" icon="sparkle" variant="small" @start="prepareTest(m)" />
              <UButton v-else size="xs" color="primary" icon="i-lucide-clipboard-check" :loading="testing === m.id" @click="takeTest(m)">{{ $t('learn.takeTest', conceptCount(m)) }}</UButton>
            </template>
            <UButton variant="ghost" size="xs" @click="setSkipped(skippedIn(m).map((l) => l.id), false)">{{ $t('learn.unskipPart') }}</UButton>
          </div>
          <ol v-if="m.lessons.length" class="lessons">
            <li v-for="l in m.lessons" :key="l.id" class="lesson" :class="[l.status, { skipped: l.skipped }]">
              <span class="st" :title="statusLabel(l.status)" aria-hidden="true">
                <Icon :name="l.status === 'done' ? 'done' : l.status === 'reading' ? 'reading' : l.status === 'planned' ? 'planned' : 'todo'" />
              </span>
              <div class="l-main">
                <p class="l-title">
                  <span class="l-n num">{{ numbered.get(l.id) }}.</span>
                  <RouterLink
                    v-if="l.status !== 'planned'"
                    :to="{ name: 'lesson', params: { id, lid: l.id } }"
                    @mouseenter="api.prefetchLesson(id, l.id)"
                    @focusin="api.prefetchLesson(id, l.id)"
                  ><Tx :t="l.title" /></RouterLink>
                  <span v-else><Tx :t="l.title" /></span>
                </p>
                <p v-if="l.summary" class="l-sum"><Tx :t="l.summary" /></p>
                <p class="l-meta small muted">
                  <span class="sr-only">{{ statusLabel(l.status) }} · </span>
                  <span v-if="l.skipped" class="skip-tag">{{ $t('learn.skipped') }} · </span>
                  <span>{{ $t('learn.concepts', l.concepts.length) }}</span>
                  <span v-if="l.langs.length && ctx.bilingual.value"> · {{ l.langs.join(' + ').toUpperCase() }}</span>
                  <span v-if="l.sources?.length" class="srcs" :title="l.sources.join('\n')"> · {{ l.sources.length }} {{ l.sources.length === 1 ? 'source' : 'sources' }}</span>
                </p>
              </div>
              <div class="l-act">
                <JobButton v-if="l.status === 'planned' && !l.skipped && canStart('lesson.create')" :job="lessonJob(l.id)" :label="$t('learn.create')" :running-label="$t('learn.writing')" variant="small" @start="createLesson(l.id)" />
                <UButton v-else-if="l.status !== 'planned'" variant="ghost" size="xs" @click="open(l)">{{ l.status === 'done' ? $t('learn.review') : l.status === 'reading' ? $t('learn.continue') : $t('learn.read') }}</UButton>
                <UDropdownMenu v-if="lessonMenuItems(m, l).length" :items="lessonMenuItems(m, l)">
                  <UButton class="row-hover-act" variant="ghost" color="neutral" size="xs" square icon="i-lucide-ellipsis" :aria-label="$t('common.more')" />
                </UDropdownMenu>
              </div>
            </li>
          </ol>
          </template>
        </div>
      </section>

      <!-- custom topic -->
      <section class="add-topic" aria-labelledby="topic-h">
        <h3 id="topic-h">{{ $t('learn.addTopic') }}</h3>
        <p class="small muted">{{ $t('learn.addTopicHint') }}</p>
        <form v-if="canStart('lesson.create')" class="row" @submit.prevent="addTopic">
          <label class="sr-only" for="topic-in">{{ $t('learn.topic') }}</label>
          <UInput id="topic-in" v-model="topic" class="min-w-0 flex-1" :placeholder="$t('learn.topicPh')" />
          <UButton type="submit" icon="i-lucide-plus" :disabled="!topic.trim()">{{ $t('learn.addTopicBtn') }}</UButton>
        </form>
        <ul v-if="topicJobs.length" class="topic-jobs">
          <li v-for="j in topicJobs" :key="j.id"><LoadingState :label="j.title" :since="j.started ?? j.created" /></li>
        </ul>
      </section>

      <!-- records -->
      <section v-if="records.length || !onDevice()" class="records" aria-labelledby="rec-h">
        <div class="section-head">
          <h2 id="rec-h">{{ $t('learn.records') }}</h2>
          <UButton v-if="!onDevice()" variant="ghost" size="xs" icon="i-lucide-plus" @click="openNewRecord">
            {{ $t('lifecycle.addRecord') }}
          </UButton>
        </div>
        <form v-if="showNewRecord" class="sheet mb-4 p-4 space-y-3" @submit.prevent="saveRecord">
          <label class="field">
            <span class="label">{{ $t('lifecycle.recordTitle') }}</span>
            <UInput v-model="recordForm.title" class="w-full" />
          </label>
          <label class="field">
            <span class="label">{{ $t('lifecycle.recordBody') }}</span>
            <UTextarea v-model="recordForm.markdown" :rows="5" class="w-full font-mono text-sm" required />
          </label>
          <div class="row">
            <UButton type="submit" color="primary" size="sm" :loading="savingRecord" :disabled="!recordForm.markdown.trim()">{{ $t('lifecycle.save') }}</UButton>
            <UButton type="button" variant="ghost" size="sm" @click="showNewRecord = false">{{ $t('lifecycle.cancel') }}</UButton>
          </div>
        </form>
        <Disclosure v-for="r in records" :key="r.id" class="record" tone="strong" block>
          <template #label>
            <span class="grow">{{ recordTitle(r.title) }}</span>
            <span class="small muted font-normal">{{ fmtDate(r.date, 'date') }}</span>
          </template>
          <div v-if="!onDevice()" class="mb-2 flex justify-end gap-1">
            <UButton variant="ghost" size="xs" icon="i-lucide-pencil" @click="openEditRecord(r)">{{ $t('lifecycle.edit') }}</UButton>
            <UButton variant="ghost" color="error" size="xs" icon="i-lucide-trash-2" @click="removeRecord(r)">{{ $t('lifecycle.delete') }}</UButton>
          </div>
          <CarrelMarkdown :source="r.markdown" :course="id" compact />
        </Disclosure>
      </section>
    </template>
  </div>
</template>

<style scoped>
.learn { container-type: inline-size; }
.section-head h2 { flex: 1 1 max-content; font: 600 1.4rem/1.2 var(--serif); }
.plan-log { max-width: 520px; margin: 16px auto 0; text-align: left; }
.pace-strip {
  display: flex; align-items: center; gap: 8px 12px; flex-wrap: wrap;
}
.pace-state { font: 600 var(--fs-sm)/1.3 var(--sans); color: var(--ink-2); }
.pace-state.success { color: var(--ok); }
.pace-state.warning { color: var(--warn); }
.pace-target { font-weight: 500; color: var(--ink-2); }
.next-card {
  border: 1px solid var(--primary-line);
  background: linear-gradient(110deg, var(--surface) 30%, var(--primary-soft));
  border-radius: var(--radius-xl);
  padding: clamp(18px, 3cqi, 28px);
  box-shadow: var(--shadow-xs);
 }
.next-body { display: flex; gap: 20px; align-items: center; justify-content: space-between; flex-wrap: wrap; }
.next-body.has-pace { margin-top: 14px; padding-top: 14px; border-top: 1px solid var(--rule); }
.next-text { flex: 1 1 240px; min-width: 0; }
.mod { margin: 6px 0 0; color: var(--primary); font-weight: 500; }
.next-title { margin: 0; font-size: clamp(1.38rem, 3cqi, 1.75rem); line-height: 1.2; text-wrap: balance; overflow-wrap: anywhere; }
.next-sum { margin: 8px 0 0; max-width: 65ch; font-size: var(--fs-ui); line-height: 1.55; color: var(--muted); }
.next-cta { display: flex; flex-direction: column; gap: 6px; align-items: flex-start; }
.next-cta p { margin: 0; max-width: 260px; }
.next-log { margin-top: 14px; padding-top: 10px; border-top: 1px solid var(--rule); }
.module {
  margin-bottom: 6px;
  border: 1px solid var(--rule);
  border-radius: var(--radius-xl);
  background: var(--surface);
  box-shadow: var(--shadow-xs);
  overflow: hidden;
  transition: border-color var(--t) var(--ease);
}
.module:hover { border-color: var(--rule-strong); }
.module + .module { margin-top: 12px; }
.mod-head { display: flex; align-items: center; gap: 10px 12px; padding: 11px 16px; background: color-mix(in srgb, var(--surface-2) 38%, var(--surface)); }
.mod-toggle { display: flex; align-items: center; gap: 8px; flex: 1 1 180px; min-width: 0; padding: 2px 0; border: 0; background: none; color: inherit; text-align: left; cursor: pointer; font: inherit; }
.mod-toggle:hover h3 { color: var(--primary); }
.mod-toggle h3 { margin: 0; font-size: .975rem; min-width: 0; overflow-wrap: anywhere; }
.mod-chev { width: 15px; height: 15px; flex: none; color: var(--muted); transition: transform var(--t-fast) var(--ease); }
.mod-chev.open { transform: rotate(90deg); }
.skip-bar { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; margin: 0 16px 10px; padding: 8px 12px; border-radius: 8px; background: var(--surface-2); }
.lesson.skipped .l-title, .lesson.skipped .l-sum { color: var(--muted); }
.skip-tag { font-weight: 600; }
.mod-bar { width: 72px; min-width: 0; }
.lessons { list-style: none; margin: 0; padding: 4px 8px; border-top: 1px solid var(--rule); }
.lesson {
  display: grid; grid-template-columns: 20px minmax(0, 1fr) auto; gap: 12px; align-items: start;
  padding: 14px 10px; border-radius: 8px;
  transition: background-color var(--t-fast) var(--ease);
}
.lesson + .lesson { position: relative; }
.lesson + .lesson::before {
  content: "";
  position: absolute;
  top: 0;
  left: 42px;
  right: 10px;
  height: 1px;
  background: var(--rule);
}
.lesson.reading { background: color-mix(in srgb, var(--primary-soft) 64%, var(--surface)); }
.reading .l-title a { color: var(--primary); font-weight: 600; }
.lesson:hover, .lesson:focus-within { background: color-mix(in srgb, var(--surface-2) 72%, transparent); }
.lesson:is(:hover, :focus-within, .reading)::before, .lesson:is(:hover, :focus-within, .reading) + .lesson::before { opacity: 0; }
.st { width: 18px; height: 18px; margin-top: 1px; color: var(--faint); display: grid; place-items: center; }
.st .ico { width: 18px; height: 18px; }
.ready .st, .reading .st { color: var(--primary); }
.done .st { color: var(--ok); }
.l-main { min-width: 0; overflow-wrap: anywhere; }
.l-title { margin: 0; font-weight: 500; font-size: .95rem; line-height: 1.4; }
.l-n { color: var(--muted); margin-right: 6px; }
.l-title a { color: var(--ink); text-decoration: none; }
.l-title a:hover { color: var(--primary); }
.planned .l-title { color: var(--muted); }
.l-sum { margin: 2px 0 0; font-size: var(--fs-sm); line-height: 1.45; color: var(--muted); }
.l-meta { margin: 4px 0 0; color: var(--muted); }
.srcs { cursor: help; }
.l-act { align-self: center; display: flex; align-items: center; gap: 2px; }
@media (hover: hover) {
  .row-hover-act { opacity: .7; transition: opacity var(--t-fast) var(--ease); }
  .mod-head:hover .row-hover-act,
  .mod-head:focus-within .row-hover-act,
  .lesson:hover .row-hover-act,
  .lesson:focus-within .row-hover-act { opacity: 1; }
}
.add-topic { margin-top: 28px; padding: 16px 18px; border: 1px dashed var(--rule-strong); border-radius: var(--radius-l); }
.add-topic h3 { margin: 0 0 4px; font-size: .975rem; }
.topic-jobs { list-style: none; padding: 0; margin: 12px 0 0; }
.topic-jobs li + li { margin-top: 6px; }
.record { border-bottom: 1px solid var(--rule); padding: 10px 0; }
.record .grow { flex: 1; min-width: 0; }
@container (max-width: 560px) {
  .mod-head { flex-wrap: wrap; gap: 6px 8px; }
  .mod-toggle { flex-basis: 100%; }
  .next-body { gap: 14px; }
  .next-cta > :deep(a) { width: 100%; justify-content: center; }
  .next-cta { width: 100%; }
  .lesson { grid-template-columns: 18px minmax(0, 1fr) auto; gap: 6px; padding: 12px 6px; }
  .lesson.planned { grid-template-columns: 18px minmax(0, 1fr); }
  .lesson + .lesson::before { left: 30px; }
  .l-n { margin-right: 3px; }
  .l-act { align-self: start; flex-direction: column; }
  .planned .l-act { grid-column: 2; flex-direction: row; flex-wrap: wrap; }
  .mod-head .row-hover-act { margin-left: auto; }
}
@media (pointer: coarse) {
  .mod-toggle { min-height: 44px; }
}
@media (prefers-reduced-motion: reduce) { .next-card, .module, .lesson { transition: none; } }
</style>
