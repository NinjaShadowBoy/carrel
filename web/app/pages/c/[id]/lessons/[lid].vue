<script setup lang="ts">
definePageMeta({ name: 'lesson', bare: true })
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import CarrelMarkdown from '~/components/CarrelMarkdown.vue'
import Icon from '~/components/Icon.vue'
import JobButton from '~/components/JobButton.vue'
import { canStart, canStudy, onDevice } from '~/stores/app'
import LangToggle from '~/components/LangToggle.vue'
import Tx from '~/components/Tx.vue'
import SelectionToolbar from '~/components/lesson/SelectionToolbar.vue'
import PromptBar from '~/components/ui/PromptBar.vue'
import ThreadCard from '~/components/lesson/ThreadCard.vue'
import type { QuizCtx } from '~/components/lesson/quiz'
import { api, ApiError, courseFileUrl, downloadUrl, exportUrl } from '~/api/client'
import type { Lang, LessonDetail, QuizBlock, TextQuoteAnchor, Thread, ThreadKind } from '~/api/types'
import { useCourse } from '~/stores/course'
import { findActiveJob, isActive, onChanged, onJob, startJob } from '~/stores/jobs'
import { reportError, toast } from '~/stores/toasts'
import { confirmDependents, confirmDialog } from '~/stores/confirm'
import { safeHttpUrl } from '~/lib/paths'
import { fmtDate } from '~/lib/format'
import { tx } from '~/lib/text'
import type { TocEntry } from '~/lib/markdown'
import { useLessonSections } from '~/composables/useLessonSections'
import { useLessonAnchors } from '~/composables/useLessonAnchors'
import { useTextSelection } from '~/composables/useTextSelection'

const { t } = useI18n()
const route = useRoute()
const router = useRouter()
const ctx = useCourse()
const id = computed(() => ctx.id.value)
const lid = computed(() => String(route.params.lid))

const d = ref<LessonDetail | null>(null)
const error = ref<string | null>(null)
const expandedThreads = ref(new Set<string>())

async function load() {
  try {
    const x = await api.lesson(id.value, lid.value)
    d.value = x
    error.value = null
  } catch (e) {
    error.value = e instanceof Error ? e.message : String(e)
  }
}
watch(lid, () => {
  d.value = null
  expandedThreads.value = new Set()
  void load()
}, { immediate: true })

onChanged((e) => {
  if (e.course !== id.value) return
  if ((e.what === 'threads' || e.what === 'lesson') && (!e.id || e.id === lid.value)) void load()
})
onJob((j, prev) => {
  if (j.course !== id.value || j.params?.lesson !== lid.value) return
  if (prev && isActive(prev) && !isActive(j)) void load()
})

// ---------------------------------------------------------------- languages and columns
const available = computed<Lang[]>(() =>
  (Object.keys(d.value?.content ?? {}) as Lang[]).filter((l) => (d.value?.content[l] ?? '').trim()),
)
interface Column {
  want: Lang
  shown: Lang | null
  missing: boolean
}
const sideBySide = computed(() => ctx.bilingual.value && ctx.contentLang.value === 'both')
const columns = computed<Column[]>(() => {
  const c = ctx.course.value!
  const wants: Lang[] = sideBySide.value
    ? [c.primary_language, ...c.languages.filter((l) => l !== c.primary_language)]
    : [ctx.lang.value]
  return wants.map((w) => {
    const has = available.value.includes(w)
    return { want: w, shown: has ? w : sideBySide.value ? null : (available.value[0] ?? null), missing: !has }
  })
})
const translateJob = (to: Lang) => findActiveJob('lesson.translate', id.value, (j) => j.params?.lesson === lid.value && j.params?.to === to)
// A lesson left half written: lesson.create finishes it in place.
const repairJob = computed(() =>
  findActiveJob('lesson.create', id.value, (j) => j.params?.lesson === lid.value),
)
async function translate(to: Lang) {
  await startJob('lesson.translate', id.value, { lesson: lid.value, to })
}
const headLang = computed<Lang>(() => columns.value[0]?.shown ?? ctx.lang.value)

// ---------------------------------------------------------------- syllabus context
const flat = computed(() =>
  (ctx.course.value?.syllabus?.modules ?? []).flatMap((m) => m.lessons.map((l) => ({ ...l, module: m }))),
)
const here = computed(() => flat.value.findIndex((l) => l.id === lid.value))
const moduleOf = computed(() => flat.value[here.value]?.module ?? ctx.course.value?.syllabus?.modules.find((m) => m.id === d.value?.meta.module))
const nextLesson = computed(() => (here.value >= 0 ? flat.value[here.value + 1] : undefined))
const nextJob = computed(() =>
  nextLesson.value
    ? findActiveJob('lesson.create', id.value, (j) => j.params?.lesson === nextLesson.value!.id)
    : undefined,
)
const primarySource = computed(() => {
  const ps = d.value?.meta.primary_source
  if (!ps) return null
  const href = ps.url.startsWith('source:') ? courseFileUrl(id.value, ps.url.slice(7)) : safeHttpUrl(ps.url)
  if (!href) return null
  return { title: ps.title, href, isLocal: ps.url.startsWith('source:'), isPdf: /\.pdf(\?|$|#)/i.test(ps.url) }
})

const inspectorSources = computed(() => {
  const out: { key: string; title: string; href: string; isLocal: boolean; isPdf: boolean }[] = []
  const seen = new Set<string>()
  if (primarySource.value) {
    seen.add(primarySource.value.href)
    out.push({ key: 'primary', ...primarySource.value })
  }
  const syl = flat.value[here.value]?.sources ?? []
  for (const raw of syl) {
    const isLocal = raw.startsWith('source:')
    const href = isLocal ? courseFileUrl(id.value, raw.slice(7)) : safeHttpUrl(raw)
    if (!href || seen.has(href)) continue
    seen.add(href)
    const label = isLocal ? raw.slice(7) : raw.replace(/^https?:\/\/(www\.)?/, '')
    out.push({ key: raw, title: label, href, isLocal, isPdf: /\.pdf(\?|$|#)/i.test(raw) })
  }
  return out
})
const inspectorOpen = ref(false)
const activeSourceKey = ref('')
const activeInspectorSource = computed(
  () => inspectorSources.value.find((s) => s.key === activeSourceKey.value) ?? inspectorSources.value[0] ?? null,
)
watch(lid, () => {
  inspectorOpen.value = false
  activeSourceKey.value = ''
})

function lessonBarMenuItems() {
  if (onDevice()) return []
  return [
    [
      {
        label: t('lifecycle.editLesson'),
        icon: 'i-lucide-pencil',
        onSelect: () => (editingLesson.value ? (editingLesson.value = false) : openEditLesson()),
      },
      {
        label: t('share.lesson'),
        icon: 'i-lucide-share',
        onSelect: () => shareLesson(),
      },
      {
        label: t('lifecycle.deleteLesson'),
        icon: 'i-lucide-trash-2',
        color: 'error' as const,
        onSelect: () => void deleteCurrentLesson(),
      },
    ],
  ]
}

// ---------------------------------------------------------------- quiz progress
const quizCtx: QuizCtx = {
  get progress() {
    return d.value?.progress.quiz ?? {}
  },
  save(qid, answer, correct) {
    if (!d.value) return
    d.value.progress.quiz[qid] = { answer, correct, at: new Date().toISOString() }
    api
      .saveProgress(id.value, lid.value, { quiz: { [qid]: { answer, correct } } })
      .then((p) => {
        if (d.value) d.value.progress = p
      })
      .catch((e) => reportError(e, t('lesson.saveFailed')))
  },
  askCheck(q: QuizBlock, answer: string) {
    void createThread('ask', t('threads.checkMessage', { prompt: q.prompt, answer }), null, headLang.value)
  },
}

const roots = new Map<Lang, HTMLElement>()
const bodyEl = ref<HTMLElement | null>(null)
const marginEl = ref<HTMLElement | null>(null)
const foldKey = computed(() => `carrel:folded:${id.value}/${lid.value}`)
let scheduleAnchors = () => {}
const sections = useLessonSections(roots, foldKey, () => scheduleAnchors())
const { toc, activeSec, folded, allFolded, syncDetails, foldAll, goTo, spy, listen } = sections
const lessonPageEl = ref<HTMLElement | null>(null)
const containerW = ref(0)
const tocOpen = ref(false)
let pageRo: ResizeObserver | null = null
const tocWide = computed(() => containerW.value >= 980)
const wide = computed(() => containerW.value >= 1120)
const useMargin = computed(() => wide.value && !sideBySide.value)
const threads = computed(() => d.value?.threads ?? [])
const anchors = useLessonAnchors({ roots, threads, useMargin, bodyEl, marginEl })
scheduleAnchors = anchors.schedule
const { activeThread, tops, marginHeight, anchored, unanchored, inlineThreads } = anchors
function onRendered(lang: Lang, root: HTMLElement, entries: TocEntry[]) {
  roots.set(lang, root)
  if (lang === columns.value[0]?.shown) toc.value = entries
  listen(root)
  syncDetails(root)
  anchors.applyAnchors(lang)
  void nextTick(spy)
}
const { sel } = useTextSelection(roots)

watch(columns, () => {
  for (const l of [...roots.keys()]) if (!columns.value.some((c) => c.shown === l)) roots.delete(l)
})

function isThreadExpanded(th: Thread) {
  return th.status === 'pending' || th.status === 'error' || expandedThreads.value.has(th.id)
}
function toggleThread(tid: string) {
  const next = new Set(expandedThreads.value)
  if (next.has(tid)) next.delete(tid)
  else next.add(tid)
  expandedThreads.value = next
  void nextTick(anchors.schedule)
}
function expandThread(tid: string) {
  if (expandedThreads.value.has(tid)) return
  const next = new Set(expandedThreads.value)
  next.add(tid)
  expandedThreads.value = next
  void nextTick(anchors.schedule)
}

function focusThread(tid: string) {
  activeThread.value = tid
  expandThread(tid)
  void nextTick(() => {
    anchors.layout()
    const card = document.querySelector<HTMLElement>(`[data-thread-card="${CSS.escape(tid)}"]`)
    if (!card) return
    const r = card.getBoundingClientRect()
    if (r.top < 70 || r.bottom > window.innerHeight) card.scrollIntoView({ block: 'nearest', behavior: 'smooth' })
    card.focus({ preventScroll: true })
  })
}
function onBodyClick(ev: MouseEvent) {
  const m = (ev.target as HTMLElement).closest?.('mark.anchor') as HTMLElement | null
  if (m?.dataset.thread) focusThread(m.dataset.thread)
}
function onBodyKeydown(ev: KeyboardEvent) {
  if (ev.key !== 'Enter' && ev.key !== ' ') return
  const m = (ev.target as HTMLElement).closest?.('mark.anchor') as HTMLElement | null
  if (!m?.dataset.thread) return
  ev.preventDefault()
  focusThread(m.dataset.thread)
}
function threadCardBindings(th: Thread, collapsible = true) {
  return {
    thread: th,
    course: id.value,
    lesson: lid.value,
    active: activeThread.value === th.id,
    collapsible,
    expanded: isThreadExpanded(th),
    onActivate: () => { activeThread.value = th.id },
    onToggle: () => toggleThread(th.id),
    onReplied: (up: Thread) => replaceThread(up),
    onEdit: (text: string) => editThread(th, text),
    onRemove: () => removeThread(th),
  }
}

async function createThread(kind: ThreadKind, text: string, anchor: TextQuoteAnchor | null, lang: Lang) {
  try {
    const th = await api.createThread(id.value, lid.value, {
      kind,
      lang,
      anchor,
      text: text || t(`threads.default.${kind}`),
    })
    if (d.value && !d.value.threads.some((x) => x.id === th.id)) d.value.threads.push(th)
    await nextTick()
    focusThread(th.id)
    return th
  } catch (e) {
    return reportError(e, t('threads.createFailed'))
  }
}
const resettingTutor = ref(false)
async function resetTutor() {
  if (!d.value?.tutor) return
  resettingTutor.value = true
  try {
    await api.resetTutor(id.value, lid.value)
    if (d.value) d.value.tutor = undefined
  } catch (e) {
    reportError(e)
  } finally {
    resettingTutor.value = false
  }
}

async function editThread(th: Thread, text: string) {
  const prev = th.messages.map((m) => ({ ...m }))
  const idx = th.messages.findIndex((m) => m.role === 'learner')
  if (idx >= 0) th.messages[idx] = { ...th.messages[idx], text }
  try {
    const up = await api.updateThread(id.value, lid.value, th.id, text, idx >= 0 ? idx : undefined)
    replaceThread(up)
  } catch (e) {
    th.messages = prev
    reportError(e)
  }
}

async function removeThread(th: Thread) {
  if (!d.value) return
  const label = t(`threads.kind.${th.kind}`)
  const prev = [...d.value.threads]
  d.value.threads = d.value.threads.filter((x) => x.id !== th.id)
  try {
    const res = await api.deleteThread(id.value, lid.value, th.id)
    if (!res.already_deleted) toast({ kind: 'ok', title: t('lifecycle.deletedToast', { label }) })
  } catch (e) {
    if (d.value) d.value.threads = prev
    reportError(e)
  }
}

const editingLesson = ref(false)
const editTitle = ref('')
const editMarkdown = ref('')
const savingLesson = ref(false)

function openEditLesson() {
  if (!d.value) return
  editTitle.value = tx(d.value.meta.title, headLang.value, ctx.primary.value)
  editMarkdown.value = d.value.content[headLang.value] ?? ''
  editingLesson.value = true
}
async function saveLessonEdit() {
  if (!d.value || !editTitle.value.trim()) return
  const lang = headLang.value
  const prevTitle = d.value.meta.title
  const prevMd = d.value.content[lang]
  const nextTitle =
    typeof prevTitle === 'string'
      ? editTitle.value.trim()
      : { ...prevTitle, [lang]: editTitle.value.trim() }
  savingLesson.value = true
  d.value.meta.title = nextTitle
  d.value.content[lang] = editMarkdown.value
  try {
    const updated = await api.updateLesson(id.value, lid.value, {
      title: nextTitle,
      markdown: editMarkdown.value,
      lang,
    })
    d.value = updated
    editingLesson.value = false
    void ctx.reload()
    toast({ kind: 'ok', title: t('lifecycle.lessonSaved') })
  } catch (e) {
    if (d.value) {
      d.value.meta.title = prevTitle
      if (prevMd !== undefined) d.value.content[lang] = prevMd
    }
    reportError(e)
  } finally {
    savingLesson.value = false
  }
}
async function deleteCurrentLesson() {
  if (!d.value) return
  const label = tx(d.value.meta.title, headLang.value, ctx.primary.value) || lid.value
  const ok = await confirmDialog({ title: t('lifecycle.deleteLesson'), description: label, confirmLabel: t('lifecycle.delete'), danger: true })
  if (!ok) return
  try {
    let res
    try {
      res = await api.deleteLesson(id.value, lid.value, false)
    } catch (e) {
      if (e instanceof ApiError && e.code === 'HAS_DEPENDENTS' && e.dependents?.length) {
        if (!(await confirmDependents(label, e))) return
        res = await api.deleteLesson(id.value, lid.value, true)
      } else {
        throw e
      }
    }
    await ctx.reload()
    await router.replace({ name: 'learn', params: { id: id.value } })
    if (!res.already_deleted) toast({ kind: 'ok', title: t('lifecycle.deletedToast', { label }) })
  } catch (e) {
    reportError(e)
  }
}
function replaceThread(up: Thread) {
  if (!d.value) return
  const i = d.value.threads.findIndex((x) => x.id === up.id)
  if (i >= 0) d.value.threads[i] = up
  else d.value.threads.push(up)
}

// ---------------------------------------------------------------- selection toolbar
async function onAct(kind: ThreadKind, text: string) {
  const s = sel.value
  if (!s) return
  sel.value = null
  window.getSelection()?.removeAllRanges()
  await createThread(kind, text, s.anchor, s.lang)
}

// ---------------------------------------------------------------- lesson-level actions
const question = ref('')
async function askLesson() {
  const q = question.value.trim()
  if (!q) return
  if (await createThread('ask', q, null, headLang.value)) question.value = ''
}

const marking = ref(false)
async function markDone() {
  marking.value = true
  try {
    const p = await api.saveProgress(id.value, lid.value, { status: 'done' })
    if (d.value) {
      d.value.progress = p
      d.value.status = 'done'
    }
    void ctx.reload()
    toast({ kind: 'ok', title: t('lesson.markedDone') })
  } catch (e) {
    reportError(e)
  } finally {
    marking.value = false
  }
}
const testing = ref(false)
async function testMe() {
  if (!d.value) return
  testing.value = true
  try {
    const a = await api.createAttempt(id.value, {
      kind: 'lesson',
      concepts: d.value.meta.concepts,
      lang: ctx.bilingual.value ? ctx.contentLang.value : undefined,
    })
    await router.push({ name: 'attempt', params: { id: id.value, aid: a.id } })
  } catch (e) {
    reportError(e, t('lesson.testFailed'))
  } finally {
    testing.value = false
  }
}
const quizStats = computed(() => {
  const q = Object.values(d.value?.progress.quiz ?? {})
  return { n: q.length, ok: q.filter((x) => x.correct === true).length }
})
const unanchoredNote = (th: Thread) => {
  if (!th.anchor) return undefined
  if (!columns.value.some((c) => c.shown === th.lang)) return t('threads.otherLanguage', { lang: t(`lang.${th.lang}`) })
  return t('threads.passageNotFound')
}

/** The lesson as a .carrel file, for a friend. No progress, no course PDFs. */
const shareLesson = () => downloadUrl(exportUrl(id.value, 'lesson', lid.value))

// Subtle reading progress rail pinned beneath the sticky header
const readProgress = ref(0)
let rafProgress = 0
function updateReadProgress() {
  rafProgress = 0
  const doc = document.documentElement
  const max = doc.scrollHeight - window.innerHeight
  readProgress.value = max > 120 ? Math.max(0, Math.min(1, window.scrollY / max)) : 0
}
function onScrollProgress() {
  if (!rafProgress) rafProgress = requestAnimationFrame(updateReadProgress)
}
function measureContainer() {
  const el = lessonPageEl.value?.parentElement ?? lessonPageEl.value
  if (el) containerW.value = el.getBoundingClientRect().width
}
onMounted(() => {
  updateReadProgress()
  measureContainer()
  const target = lessonPageEl.value?.parentElement ?? lessonPageEl.value
  if (target && typeof ResizeObserver !== 'undefined') {
    pageRo = new ResizeObserver((entries) => { containerW.value = entries[0]?.contentRect.width ?? target.getBoundingClientRect().width })
    pageRo.observe(target)
  }
  window.addEventListener('scroll', onScrollProgress, { passive: true })
  window.addEventListener('resize', onScrollProgress, { passive: true })
})
onBeforeUnmount(() => {
  if (rafProgress) cancelAnimationFrame(rafProgress)
  pageRo?.disconnect()
  window.removeEventListener('scroll', onScrollProgress)
  window.removeEventListener('resize', onScrollProgress)
})
</script>

<template>
  <div ref="lessonPageEl" class="lesson-page" :class="{ wide: useMargin, sbs: sideBySide, 'toc-on': tocWide && toc.length > 1 }">
    <div v-if="d" class="read-rail noprint" aria-hidden="true">
      <span class="read-rail-fill" :style="{ transform: `scaleX(${readProgress})` }"></span>
    </div>
    <div v-if="error && !d" class="page narrow">
      <UAlert color="error" icon="i-lucide-circle-alert" class="my-3.5" role="alert" :description="error" />
      <UButton :to="{ name: 'learn', params: { id } }" icon="i-lucide-chevron-left">{{ $t('common.back') }}</UButton>
    </div>
    <div v-else-if="!d" class="page narrow space-y-4" aria-busy="true">
      <USkeleton class="h-9 w-3/4" />
      <USkeleton class="h-4 w-1/2" />
      <USkeleton class="h-4 w-full" />
      <USkeleton class="h-4 w-11/12" />
      <USkeleton class="h-40 w-full rounded-lg" />
    </div>

    <template v-else>
      <div class="l-bar">
        <UButton :to="{ name: 'learn', params: { id } }" variant="ghost" size="xs" icon="i-lucide-chevron-left" class="-ms-2">{{ $t('lesson.backToCourse') }}</UButton>
        <span v-if="here >= 0" class="small muted pos num">{{ $t('lesson.number', { n: here + 1, total: flat.length }) }}</span>
        <span class="spacer"></span>
        <UPopover v-if="!tocWide && toc.length > 1" v-model:open="tocOpen">
          <UButton variant="ghost" color="neutral" size="xs" icon="i-lucide-list">{{ $t('lesson.contents') }}</UButton>
          <template #content>
            <nav class="toc-pop" :aria-label="$t('lesson.contents')">
              <ol><li v-for="e in toc" :key="e.id" :class="{ on: activeSec === e.index, folded: folded.has(e.index) }"><a :href="`#${e.id}`" @click.prevent="tocOpen = false; goTo(e)">{{ e.title }}</a></li></ol>
              <p v-if="quizStats.n" class="toc-quiz small muted"><Icon name="checks" /> {{ $t('lesson.quizStats', { ok: quizStats.ok, n: quizStats.n }) }}</p>
            </nav>
          </template>
        </UPopover>
        <UButton v-if="toc.length > 1" variant="ghost" size="xs" :icon="allFolded ? 'i-lucide-chevrons-up-down' : 'i-lucide-chevrons-down-up'" @click="foldAll(!allFolded)">
          {{ allFolded ? $t('lesson.expandAll') : $t('lesson.collapseAll') }}
        </UButton>
        <UButton
          v-if="inspectorSources.length"
          :variant="inspectorOpen ? 'soft' : 'ghost'"
          :color="inspectorOpen ? 'primary' : 'neutral'"
          size="xs"
          icon="i-lucide-panel-right"
          @click="inspectorOpen = !inspectorOpen"
        >
          {{ $t('lesson.sources') }} ({{ inspectorSources.length }})
        </UButton>
        <UDropdownMenu v-if="!onDevice()" :items="lessonBarMenuItems()">
          <UButton variant="ghost" color="neutral" size="xs" square icon="i-lucide-ellipsis" :aria-label="$t('common.more')" />
        </UDropdownMenu>
        <LangToggle />
      </div>

      <div class="l-shell" :class="{ 'has-toc': tocWide && toc.length > 1 }">
      <nav v-if="tocWide && toc.length > 1" class="toc" :aria-label="$t('lesson.contents')">
        <p class="toc-label">{{ $t('lesson.contents') }}</p>
        <ol>
          <li v-for="e in toc" :key="e.id" :class="{ on: activeSec === e.index, folded: folded.has(e.index) }">
            <a :href="`#${e.id}`" @click.prevent="goTo(e)">{{ e.title }}</a>
          </li>
        </ol>
        <p v-if="quizStats.n" class="toc-quiz small muted"><Icon name="checks" /> {{ $t('lesson.quizStats', { ok: quizStats.ok, n: quizStats.n }) }}</p>
      </nav>

      <div class="l-main">
      <header class="l-titles">
        <h1><Tx :t="d.meta.title" :lang="headLang" /></h1>
        <p class="l-meta">
          <span v-if="d.status === 'done'" class="meta-i done-i">
            <UIcon name="i-lucide-circle-check" class="size-3.5" aria-hidden="true" />
            {{ $t('lessonStatus.done') }}
          </span>
          <span v-if="moduleOf" class="meta-i mod"><Icon name="modules" /> <Tx :t="moduleOf.title" :lang="headLang" no-tag /></span>
          <span v-if="d.meta.minutes" class="meta-i"><Icon name="clock" /> {{ $t('lesson.minutes', d.meta.minutes) }}</span>
          <a v-if="primarySource" :href="primarySource.href" target="_blank" rel="noopener" class="meta-i src">
            <Icon name="book" /> {{ primarySource.title }}
          </a>
          <span v-if="d.meta.created" class="meta-i">{{ $t('lesson.written', { date: fmtDate(d.meta.created, 'date') }) }}</span>
        </p>
      </header>

      <UAlert v-if="d.problems?.length" color="error" icon="i-lucide-circle-alert" orientation="horizontal" class="unfinished my-3.5" role="status" :description="$t('lesson.unfinished')">
        <template v-if="canStart('lesson.create')" #actions>
          <JobButton :job="repairJob" :label="$t('lesson.finish')" :running-label="$t('lesson.finishing')" icon="pen" variant="small" @start="startJob('lesson.create', id, { lesson: lid, repair: true })" />
        </template>
      </UAlert>

      <form v-if="editingLesson" class="sheet my-4 p-4 space-y-3" @submit.prevent="saveLessonEdit">
        <label class="field">
          <span class="label">{{ $t('lifecycle.lessonTitle') }}</span>
          <UInput v-model="editTitle" class="w-full" required />
        </label>
        <label class="field">
          <span class="label">{{ $t('lifecycle.lessonContent') }} ({{ headLang.toUpperCase() }})</span>
          <UTextarea v-model="editMarkdown" :rows="14" class="w-full font-mono text-sm" />
        </label>
        <div class="row">
          <UButton type="submit" color="primary" size="sm" :loading="savingLesson" :disabled="!editTitle.trim()">{{ $t('lifecycle.save') }}</UButton>
          <UButton type="button" variant="ghost" size="sm" @click="editingLesson = false">{{ $t('lifecycle.cancel') }}</UButton>
        </div>
      </form>

      <div ref="bodyEl" class="l-body" @click="onBodyClick" @keydown="onBodyKeydown">
        <div class="cols">
          <section v-for="col in columns" :key="col.want" class="col" :aria-label="sideBySide ? $t(`lang.${col.want}`) : undefined">
            <p v-if="sideBySide" class="col-lang">{{ $t(`lang.${col.want}`) }}</p>
            <UAlert
              v-if="col.missing"
              color="info"
              icon="i-lucide-languages"
              orientation="horizontal"
              class="missing"
              :description="col.shown ? $t('lesson.notInLangShowing', { want: $t(`lang.${col.want}`), shown: $t(`lang.${col.shown}`) }) : $t('lesson.notInLang', { want: $t(`lang.${col.want}`) })"
            >
              <template v-if="canStart('lesson.translate')" #actions>
                <JobButton :job="translateJob(col.want)" :label="$t('lesson.translate', { lang: $t(`lang.${col.want}`) })" :running-label="$t('lesson.translating')" icon="globe" variant="small" @start="translate(col.want)" />
              </template>
            </UAlert>
            <CarrelMarkdown
              v-if="col.shown"
              :source="d.content[col.shown] ?? ''"
              :course="id"
              :lesson="lid"
              :quiz="quizCtx"
              :lang="col.shown"
              :sections="`sec-${col.shown}`"
              @rendered="(root, entries) => onRendered(col.shown!, root, entries)"
            />
          </section>
        </div>
        <aside v-if="useMargin" ref="marginEl" class="margin" :style="{ height: marginHeight + 'px' }" :aria-label="$t('threads.margin')">
          <ThreadCard
            v-for="th in anchored"
            :key="th.id"
            class="m-card"
            :style="{ top: (tops[th.id] ?? 0) + 'px' }"
            v-bind="threadCardBindings(th)"
          />
        </aside>
      </div>

      <!-- inline cards under their paragraph (narrow screens, side by side) -->
      <Teleport v-for="th in inlineThreads" :key="th.id" :to="anchors.slots.get(th.id)!">
        <ThreadCard
          class="i-card"
          v-bind="threadCardBindings(th)"
        />
      </Teleport>

      <footer class="l-end">
        <section class="end-actions" aria-labelledby="end-h">
          <h2 id="end-h">{{ $t('lesson.endTitle') }}</h2>
          <p v-if="quizStats.n" class="small muted">{{ $t('lesson.quizStats', { ok: quizStats.ok, n: quizStats.n }) }}</p>
          <div class="row">
            <UButton color="primary" variant="solid" size="md" icon="i-lucide-target" :loading="testing" :disabled="!d.meta.concepts.length" @click="testMe">
              {{ $t('lesson.testMe') }}
            </UButton>
            <UButton v-if="d.status !== 'done'" size="md" icon="i-lucide-check" :loading="marking" @click="markDone">
              {{ $t('lesson.markDone') }}
            </UButton>
          </div>
          <ul v-if="d.concepts.length" class="concepts">
            <li v-for="c in d.concepts" :key="c.id">
              <span class="boxes" :aria-label="$t('lesson.box', { box: c.box ?? 0 })">
                <i v-for="b in 5" :key="b" :class="{ on: (c.box ?? 0) >= b }"></i>
              </span>
              <Tx :t="c.title" :lang="headLang" />
              <span v-if="c.due" class="small muted">· {{ $t('lesson.due', { date: fmtDate(c.due, 'date') }) }}</span>
            </li>
          </ul>
          <div v-if="nextLesson" class="next">
            <p class="next-label">{{ $t('lesson.nextLesson') }}</p>
            <RouterLink v-if="nextLesson.status !== 'planned'" :to="{ name: 'lesson', params: { id, lid: nextLesson.id } }" class="next-link">
              <Tx :t="nextLesson.title" :lang="headLang" /> <Icon name="next" />
            </RouterLink>
            <div v-else class="row">
              <span class="serif next-title"><Tx :t="nextLesson.title" :lang="headLang" /></span>
              <JobButton v-if="canStart('lesson.create')" :job="nextJob" :label="$t('learn.create')" :running-label="$t('learn.writing')" icon="pen" variant="small" @start="startJob('lesson.create', id, { lesson: nextLesson.id })" />
            </div>
          </div>
        </section>

        <section class="questions" aria-labelledby="q-h">
          <h2 id="q-h">{{ $t('lesson.questions') }}</h2>
          <p v-if="d.tutor" class="tutor-note small muted">
            <span :title="$t('threads.tutorHint')">{{ $t('threads.tutorSession', d.tutor.turns) }}</span>
            <UButton variant="link" size="xs" class="px-0" :loading="resettingTutor" @click="resetTutor">{{ $t('threads.tutorReset') }}</UButton>
          </p>
          <div class="q-list">
            <ThreadCard
              v-for="th in unanchored"
              :key="th.id"
              v-bind="threadCardBindings(th, false)"
              show-quote
              :note="unanchoredNote(th)"
            />
          </div>
          <div v-if="canStudy()" class="ask-box">
            <label class="mb-2 block text-sm font-medium text-highlighted" for="ask-lesson">{{ $t('lesson.askLesson') }}</label>
            <PromptBar id="ask-lesson" v-model="question" :placeholder="$t('lesson.askLessonPh')" :send-label="$t('threads.send')" @submit="askLesson" />
            <p class="mt-1.5 text-xs text-muted">{{ $t('lesson.selectHint') }}</p>
          </div>
        </section>
      </footer>
      </div>
      </div>

      <SelectionToolbar :rect="sel?.rect ?? null" :quote="sel?.anchor.quote ?? ''" @act="onAct" @close="sel = null" />
    <Transition name="fade">
      <aside v-if="inspectorOpen && inspectorSources.length" class="src-inspector noprint" :aria-label="$t('lesson.sources')">
        <header class="src-insp-head">
          <span class="src-insp-title">{{ $t('lesson.sources') }}</span>
          <UButton variant="ghost" color="neutral" size="xs" square icon="i-lucide-x" :aria-label="$t('lesson.sourcesClose')" @click="inspectorOpen = false" />
        </header>
        <ul class="src-insp-list">
          <li v-for="src in inspectorSources" :key="src.key">
            <button
              type="button"
              class="src-insp-item"
              :class="{ active: activeInspectorSource?.key === src.key }"
              @click="activeSourceKey = src.key"
            >
              <UIcon :name="src.isPdf ? 'i-lucide-file-text' : 'i-lucide-link'" class="size-3.5 shrink-0" aria-hidden="true" />
              <span class="truncate">{{ src.title }}</span>
            </button>
            <a :href="src.href" target="_blank" rel="noopener" class="src-insp-ext" :title="$t('lesson.openExternal')">
              <UIcon name="i-lucide-external-link" class="size-3.5" aria-hidden="true" />
            </a>
          </li>
        </ul>
        <div v-if="activeInspectorSource" class="src-insp-view">
          <iframe
            v-if="activeInspectorSource.isLocal && activeInspectorSource.isPdf"
            :src="activeInspectorSource.href"
            :title="activeInspectorSource.title"
            class="src-insp-frame"
          />
          <div v-else class="src-insp-fallback">
            <p class="small muted m-0">{{ activeInspectorSource.isLocal ? activeInspectorSource.title : $t('lesson.previewUnsupported') }}</p>
            <UButton :to="activeInspectorSource.href" target="_blank" size="xs" variant="soft" trailing-icon="i-lucide-external-link">
              {{ $t('lesson.openExternal') }}
            </UButton>
          </div>
        </div>
      </aside>
    </Transition>
    </template>
  </div>
</template>

<style scoped>
.lesson-page { --read: 700px; max-width: calc(var(--read) + 2 * var(--gutter)); margin: 0 auto; padding: 0 var(--gutter) 120px; }
.lesson-page.toc-on { max-width: calc(var(--read) + 220px + 2 * var(--gutter)); }
.lesson-page.wide { --read: 680px; max-width: calc(var(--read) + 320px + 2 * var(--gutter)); }
.lesson-page.wide.toc-on { max-width: calc(var(--read) + 540px + 2 * var(--gutter)); }
.lesson-page.sbs { max-width: calc(1400px + 2 * var(--gutter)); }

.read-rail { position: fixed; top: var(--header-h); left: 0; right: 0; height: 2px; z-index: 31; pointer-events: none; background: transparent; }
.read-rail-fill { display: block; width: 100%; height: 100%; background: var(--primary); transform-origin: left center; will-change: transform; opacity: 0.85; }

.l-bar { display: flex; align-items: center; gap: 10px; padding: 14px 0 0; flex-wrap: wrap; }
.back { margin-left: -8px; }
.pos { padding-left: 10px; border-left: 1px solid var(--rule); }

.l-shell.has-toc { display: grid; grid-template-columns: 184px minmax(0, 1fr); gap: 40px; }
.l-main { min-width: 0; }
.toc { position: sticky; top: calc(var(--header-h) + 22px); align-self: start; max-height: calc(100vh - var(--header-h) - 44px); max-height: calc(100dvh - var(--header-h) - 44px); overflow-y: auto; padding: 34px 0 20px; scrollbar-width: thin; }
.toc ol, .toc-pop ol { list-style: none; margin: 0; padding: 0; border-left: 1px solid var(--rule); }
.toc-pop { width: min(300px, calc(100vw - 2 * var(--gutter))); max-height: min(60dvh, 420px); overflow-y: auto; padding: 10px 12px; }
.toc a, .toc-pop a {
  display: block; padding: 5px 8px 5px 12px; margin-left: -1px; border-left: 2px solid transparent; border-radius: 0 6px 6px 0;
  color: var(--muted); font-size: var(--fs-sm); line-height: 1.38; text-decoration: none;
  transition: color var(--t-fast), border-color var(--t-fast), background-color var(--t-fast);
}
.toc a:hover, .toc-pop a:hover { color: var(--ink); background: color-mix(in srgb, var(--surface-2) 60%, transparent); }
.toc li.on a, .toc-pop li.on a { color: var(--ink); border-left-color: var(--primary); background: color-mix(in srgb, var(--primary-soft) 55%, transparent); font-weight: 500; }
.toc li.folded a, .toc-pop li.folded a { color: var(--faint); }
.toc li.folded.on a, .toc li.folded a:hover, .toc-pop li.folded.on a, .toc-pop li.folded a:hover { color: var(--ink-2); }
.toc-quiz { display: flex; align-items: center; gap: 6px; margin: 16px 0 0; }
.toc-quiz .ico { width: 14px; height: 14px; }

.l-titles { max-width: var(--read); padding: 30px 0 8px; }
.l-meta .mod { color: var(--ink-2); font-weight: 500; }
.l-meta .done-i { color: var(--ok); font-weight: 600; }
.toc-label, .next-label { margin: 0 0 8px; font-size: var(--fs-sm); font-weight: 600; color: var(--muted); }
.l-titles h1 { font-size: clamp(1.75rem, 1.38rem + 1.3vw, 2.35rem); letter-spacing: -0.028em; line-height: 1.14; margin: 0 0 14px; }
.l-meta { display: flex; gap: 6px 16px; flex-wrap: wrap; align-items: center; margin: 0; font-size: var(--fs-sm); color: var(--muted); }
.meta-i { display: inline-flex; align-items: center; gap: 5px; }
.meta-i .ico, .l-meta .tag .ico { width: 14px; height: 14px; }
.src { color: var(--ink-2); text-decoration: none; }
.src:hover { color: var(--primary); text-decoration: underline; }

.l-body { position: relative; display: grid; grid-template-columns: minmax(0, var(--read)); gap: 24px; padding-top: 8px; }
.wide .l-body { grid-template-columns: minmax(0, var(--read)) 296px; }
.cols { display: grid; gap: 48px; grid-template-columns: minmax(0, 1fr); }
.sbs .cols { grid-template-columns: repeat(auto-fit, minmax(min(100%, 420px), 1fr)); }
.sbs .l-body { grid-template-columns: minmax(0, 1fr); }
.col { min-width: 0; }
.col-lang { font: 600 var(--fs-xs)/1.3 var(--sans); color: var(--muted); border-bottom: 1px solid var(--rule); padding-bottom: 7px; margin: 0 0 18px; }
.missing { margin-top: 0; margin-bottom: 24px; }
.margin { position: relative; }
.m-card { position: absolute; left: 0; right: 0; transition: top var(--t) var(--ease); }
.col :deep(.thread-slot) { margin: -0.35em 0 1.05em; display: grid; gap: 8px; }
.col :deep(li > .thread-slot) { margin: 6px 0 6px; }
.col :deep(.lsec-body > .thread-slot:first-child) { margin: 4px 0 1em; }
.col :deep(.code-block + .thread-slot),
.col :deep(.table-wrap + .thread-slot),
.col :deep(.alert + .thread-slot),
.col :deep(blockquote + .thread-slot) { margin-top: -0.5em; }
.col :deep(.thread-slot:empty) { display: none; }
.l-end { max-width: var(--read); margin-top: 52px; }
.end-actions {
  padding: 20px 22px;
  border: 1px solid var(--rule);
  border-radius: 10px;
  background: var(--surface);
}
.end-actions h2, .questions h2 { font-size: 1.08rem; margin: 0 0 6px; }
.end-actions .row { margin-top: 14px; }
.concepts { list-style: none; padding: 0; margin: 18px 0 0; display: grid; gap: 8px; font-size: var(--fs-ui); }
.concepts li { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; }
.boxes { display: inline-flex; gap: 2.5px; }
.boxes i { width: 8px; height: 8px; border-radius: 2px; background: var(--surface-3); transition: background-color var(--t-fast); }
.boxes i.on { background: var(--primary); }
.next { margin-top: 18px; padding-top: 16px; border-top: 1px solid var(--rule); }
.next-link {
  display: inline-flex; align-items: center; gap: 8px; padding: 6px 10px; margin: -6px -10px; border-radius: 8px;
  font-weight: 600; font-size: 1rem; text-decoration: none; color: var(--ink);
  transition: background-color var(--t-fast), color var(--t-fast);
}
.next-link:hover { color: var(--primary); background: var(--primary-soft); text-decoration: none; }
.next-link .ico { width: 16px; height: 16px; transition: transform var(--t-fast) var(--ease); }
.next-link:hover .ico { transform: translateX(3px); }
.next-title { font-weight: 600; }
.questions { margin-top: 36px; }
.q-list { display: grid; grid-template-columns: minmax(0, 1fr); gap: 12px; margin: 12px 0 18px; }
.q-list:empty { display: none; }
.tutor-note { display: flex; flex-wrap: wrap; align-items: center; gap: 4px 8px; margin: 0 0 10px; }
.ask-box { margin-top: 14px; }
.src-inspector {
  position: fixed; top: var(--header-h); right: 0; bottom: 0; z-index: 45; width: min(460px, 100vw); max-width: 100%;
  display: flex; flex-direction: column; background: var(--surface); border-left: 1px solid var(--rule-strong); box-shadow: var(--shadow-pop);
}
@media (max-width: 640px) { .src-inspector { width: 100vw; border-left: 0; } }
.src-insp-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 10px 14px;
  border-bottom: 1px solid var(--rule);
}
.src-insp-title { font: 600 var(--fs-sm)/1.2 var(--sans); color: var(--ink); }
.src-insp-list { list-style: none; margin: 0; padding: 8px 10px; display: grid; gap: 4px; border-bottom: 1px solid var(--rule); max-height: 180px; overflow-y: auto; }
.src-insp-list li { display: flex; align-items: center; gap: 4px; }
.src-insp-item {
  flex: 1;
  min-width: 0;
  display: flex;
  align-items: center;
  gap: 7px;
  padding: 6px 8px;
  border: 0;
  border-radius: 6px;
  background: transparent;
  color: var(--ink-2);
  font-size: var(--fs-xs);
  text-align: left;
  cursor: pointer;
}
.src-insp-item:hover { background: var(--surface-2); color: var(--ink); }
.src-insp-item.active { background: var(--surface-2); color: var(--ink); font-weight: 600; }
.src-insp-ext { display: grid; place-items: center; width: 26px; height: 26px; color: var(--muted); border-radius: 6px; flex: none; }
.src-insp-ext:hover { background: var(--surface-2); color: var(--ink); }
.src-insp-view { flex: 1; min-height: 0; display: flex; flex-direction: column; }
.src-insp-frame { flex: 1; width: 100%; border: 0; background: var(--bg); }
.src-insp-fallback { padding: 20px; display: grid; justify-items: start; gap: 10px; }
</style>
