<script setup lang="ts">
definePageMeta({ name: 'home' })
import { computed, onBeforeUnmount, onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import Tx from '~/components/Tx.vue'
import AiSetupCard from '~/components/AiSetupCard.vue'
import AgentCommandsChoice from '~/components/AgentCommandsChoice.vue'
import PackageImportDialog from '~/components/PackageImportDialog.vue'
import { needsSetup } from '~/stores/aiSetup'
import CourseIcon from '~/components/CourseIcon.vue'
import { api } from '~/api/client'
import type { CourseCard, PendingPackage } from '~/api/types'
import { app, onDevice } from '~/stores/app'
import { library, loadCourses } from '~/stores/library'
import { activeJobs, onChanged, onJob } from '~/stores/jobs'
import { accentStyle, applyAccent } from '~/lib/color'
import { writeCourseDrag } from '~/lib/drag'
import { daysUntil, fmtDate, fmtNumber, fmtPct } from '~/lib/format'
import { confirmDialog } from '~/stores/confirm'
import { reportError } from '~/stores/toasts'
import { useUiStore, type DashboardFilter, type DashboardSort } from '~/stores/ui'
import { morphPartStyle } from '~/composables/useCourseMorph'

const { t } = useI18n()
const router = useRouter()
const uiStore = useUiStore()

applyAccent(null)

// ---------------------------------------------------------------- shared packages
const pkgOpen = ref(false)
const pkgFile = ref<File | null>(null)
const pkgPending = ref<PendingPackage | null>(null)
const pending = ref<PendingPackage[]>([])
const dragDepth = ref(0)
const isDragging = computed(() => dragDepth.value > 0 && !onDevice())

/** `.carrel` files someone copied into the library folder. */
async function loadPending() {
  if (onDevice()) return
  try {
    pending.value = await api.pendingImports()
  } catch {
    pending.value = [] // no library open: nothing to list
  }
}
function openFile(f: File | undefined) {
  if (!f || !/\.carrel$/i.test(f.name)) return
  pkgPending.value = null
  pkgFile.value = f
  pkgOpen.value = true
}
function openPending(p: PendingPackage) {
  pkgFile.value = null
  pkgPending.value = p
  pkgOpen.value = true
}
async function dismissPending(p: PendingPackage) {
  const label = p.title ?? p.name
  const ok = await confirmDialog({ title: t('lifecycle.dismiss'), description: label, confirmLabel: t('lifecycle.delete'), danger: true })
  if (!ok) return
  const snapshot = [...pending.value]
  pending.value = pending.value.filter((item) => item.path !== p.path)
  try {
    await api.deletePendingImport(p.path)
  } catch (e) {
    pending.value = snapshot
    reportError(e)
  }
}
function pick(ev: Event) {
  const input = ev.target as HTMLInputElement
  openFile(input.files?.[0])
  input.value = ''
}
function onDragEnter(ev: DragEvent) {
  if (ev.dataTransfer?.types?.includes('Files')) dragDepth.value++
}
function onDragLeave() {
  dragDepth.value = Math.max(0, dragDepth.value - 1)
}
function drop(ev: DragEvent) {
  dragDepth.value = 0
  openFile(ev.dataTransfer?.files?.[0])
}
function imported() {
  void loadCourses()
  void loadPending()
}
const focusedCard = ref(-1)
function onHomeKey(ev: KeyboardEvent) {
  if (ev.metaKey || ev.ctrlKey || ev.altKey) return
  const el = ev.target as HTMLElement | null
  if (el && (el.isContentEditable || /^(INPUT|TEXTAREA|SELECT)$/.test(el.tagName))) return
  if (document.querySelector('[role="dialog"]')) return
  const list = cards.value
  if (ev.key === 'r' && topDueCourse.value && !reviewing.value) {
    ev.preventDefault()
    void reviewNow()
    return
  }
  if (!list.length) return
  if (ev.key === 'j') {
    ev.preventDefault()
    focusedCard.value = focusedCard.value < 0 ? 0 : Math.min(list.length - 1, focusedCard.value + 1)
    document.querySelectorAll<HTMLAnchorElement>('.course-card .stretched')[focusedCard.value]?.focus()
  } else if (ev.key === 'k') {
    ev.preventDefault()
    focusedCard.value = focusedCard.value <= 0 ? 0 : focusedCard.value - 1
    document.querySelectorAll<HTMLAnchorElement>('.course-card .stretched')[focusedCard.value]?.focus()
  } else if (ev.key === 'Enter' && focusedCard.value >= 0 && list[focusedCard.value]) {
    if (el?.classList.contains('stretched')) return
    ev.preventDefault()
    void router.push({ name: 'learn', params: { id: list[focusedCard.value]!.id } })
  }
}
onMounted(() => {
  void loadCourses()
  void loadPending()
  window.addEventListener('keydown', onHomeKey)
})
onBeforeUnmount(() => {
  window.removeEventListener('keydown', onHomeKey)
})
onChanged(() => {
  void loadCourses()
  void loadPending()
})
onJob((j, prev) => {
  if (prev && prev.status !== j.status) void loadCourses()
})

// Claude Code checks each command a task runs: ask the learner once (PC only).
const askCommands = computed(() => {
  const i = app.info
  return !!i && !onDevice() && i.settings.provider === 'claude' && !i.settings.agent_commands &&
    !!i.providers.find((p) => p.id === 'claude')?.available
})

const totalDue = computed(() => library.cards.reduce((s, c) => s + (c.stats?.due ?? 0), 0))
const avgProgress = computed(() => {
  if (!library.cards.length) return 0
  const sum = library.cards.reduce((s, c) => s + (c.stats?.mastery ?? 0), 0)
  return sum / library.cards.length
})
const bestExam = computed(() => {
  const scored = library.cards.filter((c) => c.stats?.last_score != null)
  if (!scored.length) return null
  const top = [...scored].sort((a, b) => (b.stats.last_score ?? 0) - (a.stats.last_score ?? 0))[0]!
  return { score: top.stats.last_score!, label: top.short || top.id }
})
const topDueCourse = computed(() =>
  [...library.cards].filter((c) => (c.stats?.due ?? 0) > 0).sort((a, b) => (b.stats?.due ?? 0) - (a.stats?.due ?? 0))[0] ?? null,
)
const isCompleted = (c: CourseCard) =>
  (c.stats?.lessons_planned ?? 0) > 0 && (c.stats?.lessons_done ?? 0) >= (c.stats?.lessons_planned ?? 0)
const matchesFilter = (c: CourseCard, f: DashboardFilter) =>
  f === 'due' ? (c.stats?.due ?? 0) > 0 : f === 'completed' ? isCompleted(c) : f === 'in_progress' ? !isCompleted(c) && ((c.stats?.lessons_done ?? 0) > 0 || (c.stats?.lessons_ready ?? 0) > 0) : true
const filterTabs = computed<{ id: DashboardFilter; label: string; count: number }[]>(() => [
  { id: 'all', label: t('dashboard.filterAll'), count: library.cards.length },
  { id: 'due', label: t('dashboard.filterDue'), count: library.cards.filter((c) => matchesFilter(c, 'due')).length },
  { id: 'in_progress', label: t('dashboard.filterInProgress'), count: library.cards.filter((c) => matchesFilter(c, 'in_progress')).length },
  { id: 'completed', label: t('dashboard.filterCompleted'), count: library.cards.filter((c) => matchesFilter(c, 'completed')).length },
])
const sortOptions = computed<{ value: DashboardSort; label: string }[]>(() => [
  { value: 'due', label: t('dashboard.sortDue') },
  { value: 'alpha', label: t('dashboard.sortAlpha') },
  { value: 'progress', label: t('dashboard.sortProgress') },
])
const cards = computed(() => {
  const filtered = library.cards.filter((c) => matchesFilter(c, uiStore.dashboardFilter))
  const sort = uiStore.dashboardSort
  return [...filtered].sort((a, b) => {
    if (sort === 'due') {
      const diff = (b.stats?.due ?? 0) - (a.stats?.due ?? 0)
      return diff !== 0 ? diff : a.title.localeCompare(b.title)
    }
    if (sort === 'progress') {
      const diff = (b.stats?.mastery ?? 0) - (a.stats?.mastery ?? 0)
      return diff !== 0 ? diff : a.title.localeCompare(b.title)
    }
    return a.title.localeCompare(b.title)
  })
})
const reviewing = ref(false)
async function reviewNow() {
  const c = topDueCourse.value
  if (!c) return
  reviewing.value = true
  try {
    const attempt = await api.createAttempt(c.id, { kind: 'sprint', count: 5, minutes: 5, mode: 'screen' })
    await router.push({ name: 'attempt', params: { id: c.id, aid: attempt.id } })
  } catch {
    await router.push({ name: 'practice', params: { id: c.id } })
  } finally {
    reviewing.value = false
  }
}
const running = (c: CourseCard) => activeJobs.value.filter((j) => j.course === c.id).length || c.running_jobs
const examIn = (c: CourseCard) => (c.exam_date ? daysUntil(c.exam_date) : null)
const showPace = (c: CourseCard) => {
  const d = c.daily_target
  return !!d && d.status !== 'past' && d.status !== 'complete' && d.minutes_today > 0
}
// Hide the short name when it's just the title (or folder name) again: "Droitdunumerique" over "Droit du numerique".
const dup = (c: CourseCard) => {
  const fold = (s: string) => s.toLowerCase().replace(/[^a-z0-9]+/g, '')
  return fold(c.short || c.id) === fold(c.title)
}
function onCourseDragStart(ev: DragEvent, c: CourseCard) {
  if (c.restricted) {
    ev.preventDefault()
    return
  }
  writeCourseDrag(ev.dataTransfer, {
    id: c.id,
    label: c.short || c.title,
    color: c.color,
  })
}
</script>

<template>
  <div
    class="page home-page"
    @dragenter.prevent="onDragEnter"
    @dragover.prevent
    @dragleave.prevent="onDragLeave"
    @drop.prevent="drop"
  >
    <Transition name="fade">
      <div v-if="isDragging" class="drop-overlay" aria-hidden="true">
        <div class="drop-card">
          <UIcon name="i-lucide-package-plus" class="size-7 text-primary" />
          <p class="drop-title">{{ $t('ux.dropPackageTitle') }}</p>
          <p class="small muted m-0">{{ $t('ux.dropPackageHint') }}</p>
        </div>
      </div>
    </Transition>

    <header class="lib-head">
      <h1>{{ app.info?.library?.name ?? 'Carrel' }}</h1>
      <div v-if="!onDevice()" class="row head-actions">
        <UButton as="label" variant="ghost" color="neutral" size="sm" icon="i-lucide-upload" :title="$t('pkg.dropHint')">
          {{ $t('pkg.importButton') }}
          <input type="file" accept=".carrel" class="sr-only" @change="pick" />
        </UButton>
        <UButton to="/library" variant="ghost" color="neutral" size="sm" icon="i-lucide-folder-sync" class="desk-hide-switcher">{{ $t('home.switchLibrary') }}</UButton>
        <UButton to="/new" color="primary" variant="solid" size="sm" icon="i-lucide-plus">{{ $t('home.newCourse') }}</UButton>
      </div>
    </header>

    <AiSetupCard v-if="needsSetup && !onDevice()" />
    <!-- asked once: may AI tasks run the commands they need without stopping? -->
    <AgentCommandsChoice v-else-if="askCommands" />

    <UAlert v-if="library.error" color="error" icon="i-lucide-circle-alert" class="my-3.5" role="alert" :description="library.error" />

    <section v-if="!onDevice() && pending.length" class="shared" aria-labelledby="shared-h">
      <h3 id="shared-h">{{ $t('pkg.pendingTitle') }}</h3>
      <p class="small muted">{{ $t('pkg.pendingHint') }}</p>
      <ul>
        <li v-for="p in pending" :key="p.path">
          <div class="pi">
            <span class="nm">{{ p.title ?? p.name }}</span>
            <span class="small muted">{{ p.kind ? $t(`pkg.kind.${p.kind}`) : $t('pkg.pendingError') }}</span>
          </div>
          <span v-if="p.error" class="small err">{{ p.error }}</span>
          <UButton v-else size="xs" color="primary" @click="openPending(p)">{{ $t('pkg.pendingImport') }}</UButton>
          <UButton
            size="xs"
            variant="ghost"
            color="neutral"
            square
            icon="i-lucide-trash-2"
            :aria-label="$t('lifecycle.deletePending')"
            :title="$t('lifecycle.deletePending')"
            @click="dismissPending(p)"
          />
        </li>
      </ul>
    </section>

    <section v-if="library.loaded && library.cards.length" class="summary-bar" :aria-label="$t('dashboard.kpiLabel')">
      <div class="summary-item" :class="{ 'is-hot': totalDue > 0 }">
        <strong class="summary-val num">{{ fmtNumber(totalDue) }}</strong>
        <span class="summary-lbl">{{ $t('dashboard.dueToday', totalDue) }}</span>
        <UButton
          v-if="topDueCourse"
          size="xs"
          color="primary"
          variant="solid"
          trailing-icon="i-lucide-arrow-right"
          :loading="reviewing"
          @click="reviewNow"
        >
          {{ $t('dashboard.reviewNow') }}
        </UButton>
      </div>
      <span class="summary-sep" aria-hidden="true"></span>
      <div class="summary-item">
        <strong class="summary-val num">{{ fmtPct(avgProgress) }}</strong>
        <span class="summary-lbl">{{ $t('dashboard.avgProgress') }}</span>
      </div>
      <span class="summary-sep" aria-hidden="true"></span>
      <div class="summary-item">
        <strong class="summary-val num">
          <template v-if="bestExam">{{ fmtNumber(bestExam.score, 1) }}<span class="summary-sub">/20</span></template>
          <span v-else class="summary-sub">—</span>
        </strong>
        <span class="summary-lbl">
          {{ $t('dashboard.lastExamScore') }}<template v-if="bestExam"> · {{ bestExam.label }}</template>
        </span>
      </div>
    </section>

    <div v-if="library.loaded && library.cards.length" class="dash-toolbar">
      <div class="dash-tabs" role="tablist" :aria-label="$t('dashboard.filterLabel')">
        <button
          v-for="tab in filterTabs"
          :key="tab.id"
          type="button"
          role="tab"
          class="dash-tab"
          :aria-selected="uiStore.dashboardFilter === tab.id"
          :class="{ active: uiStore.dashboardFilter === tab.id }"
          @click="uiStore.dashboardFilter = tab.id"
        >
          {{ tab.label }} <span class="tab-cnt num">({{ tab.count }})</span>
        </button>
      </div>
      <div class="dash-controls">
        <USelect
          v-model="uiStore.dashboardSort"
          :items="sortOptions"
          size="xs"
          class="dash-sort"
          :aria-label="$t('dashboard.sortLabel')"
        />
        <div class="view-toggle" role="group" :aria-label="$t('dashboard.viewLabel')">
          <button
            type="button"
            class="vt-btn"
            :class="{ active: uiStore.dashboardView === 'grid' }"
            :aria-label="$t('dashboard.viewGrid')"
            :title="$t('dashboard.viewGrid')"
            @click="uiStore.dashboardView = 'grid'"
          >
            <UIcon name="i-lucide-layout-grid" class="size-3.5" aria-hidden="true" />
          </button>
          <button
            type="button"
            class="vt-btn"
            :class="{ active: uiStore.dashboardView === 'list' }"
            :aria-label="$t('dashboard.viewList')"
            :title="$t('dashboard.viewList')"
            @click="uiStore.dashboardView = 'list'"
          >
            <UIcon name="i-lucide-list" class="size-3.5" aria-hidden="true" />
          </button>
        </div>
      </div>
    </div>

    <div v-if="!library.loaded" class="grid-cards shelf" aria-busy="true">
      <div v-for="n in 4" :key="n" class="sheet p-4 space-y-4">
        <div class="flex items-center gap-3">
          <USkeleton class="size-9 rounded-lg" />
          <div class="flex-1 space-y-2">
            <USkeleton class="h-3 w-16" />
            <USkeleton class="h-4 w-3/4" />
          </div>
        </div>
        <USkeleton class="h-8 w-2/3" />
        <USkeleton class="h-10 w-full" />
      </div>
    </div>

    <UEmpty v-else-if="!library.cards.length" icon="i-lucide-library-big" :title="$t('home.emptyTitle')" :description="$t('home.emptyBody')">
      <template v-if="!onDevice()" #actions>
        <UButton to="/new" color="primary" variant="solid" icon="i-lucide-plus">{{ $t('home.newCourse') }}</UButton>
      </template>
    </UEmpty>

    <UEmpty v-else-if="!cards.length" icon="i-lucide-filter" :title="$t('dashboard.noMatches')">
      <template #actions>
        <UButton size="xs" variant="soft" @click="uiStore.dashboardFilter = 'all'">{{ $t('dashboard.filterAll') }}</UButton>
      </template>
    </UEmpty>

    <ul v-else class="shelf" :class="uiStore.dashboardView === 'list' ? 'list-cards' : 'grid-cards'">
      <li
        v-for="c in cards"
        :key="c.id"
        class="course-card accent-scope"
        :class="{ 'is-draggable': !c.restricted }"
        :draggable="!c.restricted"
        :style="[accentStyle(c.color), morphPartStyle(c.id, 'shell')]"
        @dragstart="onCourseDragStart($event, c)"
        @mouseenter="api.prefetchCourse(c.id)"
        @focusin="api.prefetchCourse(c.id)"
      >
        <div class="card-main">
          <div class="top">
            <span class="card-icon-wrap" :style="morphPartStyle(c.id, 'icon')">
              <CourseIcon :course="c" :size="32" />
            </span>
            <div class="titles">
              <h2 class="title" :style="morphPartStyle(c.id, 'title')">
                <RouterLink :to="{ name: 'learn', params: { id: c.id } }" class="stretched">{{ c.title }}</RouterLink>
              </h2>
              <p class="subline">
                <template v-if="!dup(c)">{{ c.short || c.id }} · </template>{{ c.languages.map((l) => l.toUpperCase()).join('/') }}
              </p>
            </div>
            <div class="mastery-chip" :title="`${$t('home.mastery')} ${fmtPct(c.stats?.mastery ?? 0)}`">
              <span class="mastery-val num">{{ fmtPct(c.stats?.mastery ?? 0) }}</span>
              <span class="mastery-track" aria-hidden="true">
                <span class="mastery-fill" :style="{ width: `${Math.round((c.stats?.mastery ?? 0) * 100)}%` }"></span>
              </span>
            </div>
          </div>

          <dl class="facts">
            <div>
              <dt>{{ $t('home.due') }}</dt>
              <dd class="num" :class="{ hot: (c.stats?.due ?? 0) > 0 }">{{ fmtNumber(c.stats?.due ?? 0) }}</dd>
            </div>
            <div>
              <dt>{{ $t('home.lessons') }}</dt>
              <dd class="num">
                {{ fmtNumber(c.stats?.lessons_done ?? 0) }}<span class="muted">/{{ fmtNumber(c.stats?.lessons_planned ?? 0) }}</span>
              </dd>
            </div>
            <div>
              <dt>{{ $t('home.lastScore') }}</dt>
              <dd class="num">
                <template v-if="c.stats?.last_score != null">{{ fmtNumber(c.stats.last_score, 1) }}<span class="muted">/20</span></template>
                <span v-else class="muted">—</span>
              </dd>
            </div>
          </dl>

          <div class="foot">
            <RouterLink
              v-if="c.next_lesson"
              class="next"
              :to="
                c.next_lesson.status === 'planned'
                  ? { name: 'learn', params: { id: c.id } }
                  : { name: 'lesson', params: { id: c.id, lid: c.next_lesson.id } }
              "
            >
              <span class="nt"><Tx :t="c.next_lesson.title" :lang="app.info?.settings.ui_lang" no-tag /></span>
              <UIcon name="i-lucide-arrow-right" class="next-arrow size-3.5 shrink-0" aria-hidden="true" />
            </RouterLink>
            <span v-else class="small muted">{{ c.stats?.lessons_planned ? $t('home.allDone') : $t('home.notPlanned') }}</span>
            <p
              v-if="running(c) || c.new_materials || c.restricted || (examIn(c) !== null && examIn(c)! >= 0) || showPace(c)"
              class="meta-line"
            >
              <span v-if="running(c)" class="meta-live">
                <span class="spin" style="width: 11px; height: 11px" aria-hidden="true"></span>{{ $t('home.running', running(c)) }}
              </span>
              <span v-if="c.new_materials" class="new-files-pill">{{ $t('home.newFiles', c.new_materials) }}</span>
              <span
                v-if="examIn(c) !== null && examIn(c)! >= 0"
                :class="{ 'meta-warn': examIn(c)! <= 14 }"
                :title="fmtDate(c.exam_date, 'date')"
              >
                {{ $t('home.examIn', examIn(c)!) }}
              </span>
              <span v-if="showPace(c)" :title="$t('pacing.title')">~{{ c.daily_target!.minutes_today }} min/d</span>
              <span v-if="c.restricted">{{ $t('home.restricted') }}</span>
            </p>
          </div>
        </div>
      </li>
    </ul>

    <PackageImportDialog v-if="!onDevice()" v-model:open="pkgOpen" :file="pkgFile" :pending="pkgPending" @imported="imported" />
  </div>
</template>

<style scoped>
.drop-overlay {
  position: fixed;
  inset: 0;
  z-index: 90;
  display: grid;
  place-items: center;
  padding: 24px;
  background: color-mix(in srgb, var(--bg) 82%, transparent);
  backdrop-filter: blur(6px);
  -webkit-backdrop-filter: blur(6px);
  pointer-events: none;
}
.drop-card {
  display: grid;
  justify-items: center;
  gap: 8px;
  padding: 36px 48px;
  border-radius: 16px;
  border: 1.5px dashed var(--primary);
  background: var(--surface);
  box-shadow: var(--shadow-pop);
  text-align: center;
}
.drop-title {
  margin: 0;
  font: 600 1.05rem/1.3 var(--serif);
  color: var(--ink);
}
.lib-head {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 10px 18px;
  flex-wrap: wrap;
  margin: 0 0 18px;
  min-width: 0;
}
.lib-head h1 { margin: 0; font-size: clamp(1.3rem, 1.15rem + 0.6vw, 1.65rem); min-width: 0; overflow-wrap: anywhere; }
.head-actions { gap: 6px; flex-wrap: wrap; max-width: 100%; }
.shared { border: 1px solid var(--rule); border-radius: var(--radius-l); background: var(--surface); padding: 14px 16px; margin: 0 0 20px; }
.shared h3 { margin: 0 0 4px; font-size: 0.95rem; }
.shared ul { list-style: none; margin: 10px 0 0; padding: 0; display: grid; gap: 8px; }
.shared li { display: flex; align-items: center; gap: 12px; flex-wrap: wrap; }
.shared .pi { display: flex; flex-direction: column; min-width: 0; flex: 1; }
.shared .nm { font-weight: 500; overflow-wrap: anywhere; }
.shared .err { color: var(--bad); }

.shelf { list-style: none; margin: 0; padding: 0; }
.course-card {
  position: relative;
  display: flex;
  overflow: hidden;
  background: var(--surface);
  border: 1px solid var(--rule);
  border-radius: var(--radius-xl);
  transition: border-color 160ms var(--ease-out-quint), transform 180ms var(--ease-out-quint), box-shadow 180ms var(--ease-out-quint);
}
.course-card:hover {
  border-color: var(--rule-strong);
  transform: translateY(-1px);
  box-shadow: var(--shadow-s);
}
.course-card:active {
  transform: translateY(0) scale(0.99);
}
.card-icon-wrap {
  display: inline-flex;
  flex: none;
}
.course-card.is-draggable { cursor: grab; }
.course-card.is-draggable:active { cursor: grabbing; }
.course-card:focus-within { outline: 2px solid var(--primary); outline-offset: 2px; }
.card-main { flex: 1; min-width: 0; padding: 16px; display: flex; flex-direction: column; gap: 14px; }
.top { display: flex; gap: 11px; justify-content: space-between; align-items: flex-start; min-height: 40px; }
.titles { min-width: 0; flex: 1; }
.title { margin: 0; font-family: var(--sans); font-size: 0.95rem; font-weight: 600; line-height: 1.3; letter-spacing: -0.015em; }
.title a { color: var(--ink); text-decoration: none; }
.subline { margin: 2px 0 0; font: 500 var(--fs-xs)/1.3 var(--sans); color: var(--muted); }
.stretched::after { content: ""; position: absolute; inset: 0; z-index: 0; border-radius: inherit; }
.stretched:focus-visible { outline: none; }

.mastery-chip { display: flex; flex-direction: column; align-items: flex-end; gap: 5px; flex: none; padding-top: 2px; }
.mastery-val { font: 600 var(--fs-xs)/1 var(--sans); color: var(--muted); }
.mastery-track { display: block; width: 48px; height: 4px; border-radius: 999px; background: var(--surface-3); overflow: hidden; }
.mastery-fill { display: block; height: 100%; border-radius: 999px; background: var(--course-deco); transition: width 260ms var(--ease); }

.facts {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 8px;
  margin: auto 0 0;
}
.facts dt { font: 500 var(--fs-xs)/1.25 var(--sans); color: var(--muted); }
.facts dd { margin: 2px 0 0; font: 600 0.95rem/1.2 var(--sans); color: var(--ink); }
.facts dd.hot { color: var(--primary); }

.foot { display: flex; flex-direction: column; gap: 6px; padding-top: 10px; border-top: 1px solid var(--rule); }
.next {
  position: relative;
  z-index: 1;
  text-decoration: none;
  color: var(--ink-2);
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 4px 6px;
  margin: -4px -6px;
  border-radius: 6px;
  transition: background-color var(--t-fast) var(--ease), color var(--t-fast);
}
.next:hover { background: var(--surface-2); color: var(--ink); text-decoration: none; }
.nt { font-size: var(--fs-sm); font-weight: 500; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.next-arrow { color: var(--faint); transition: transform var(--t-fast) var(--ease), color var(--t-fast); }
.next:hover .next-arrow { color: var(--ink); transform: translateX(2px); }
.meta-line {
  margin: 0;
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 4px 10px;
  font: 500 var(--fs-xs)/1.35 var(--sans);
  color: var(--muted);
  position: relative;
  z-index: 1;
}
.meta-line > span:not(:last-child)::after {
  content: "·";
  margin-left: 10px;
  color: var(--faint);
}
.meta-live { display: inline-flex; align-items: center; gap: 6px; color: var(--primary); }
.meta-warn { color: var(--warn); }
.new-files-pill {
  display: inline-flex;
  align-items: center;
  color: var(--primary);
  font-weight: 600;
}

.summary-bar {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 10px 18px;
  padding: 12px 0;
  margin: 0 0 18px;
  border-top: 1px solid var(--rule);
  border-bottom: 1px solid var(--rule);
}
.summary-item {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}
.summary-item.is-hot .summary-val { color: var(--primary); }
.summary-val { font: 650 1.05rem/1 var(--sans); color: var(--ink); }
.summary-sub { font-size: var(--fs-sm); font-weight: 500; color: var(--muted); }
.summary-lbl { font-size: var(--fs-sm); color: var(--muted); }
.summary-sep { width: 1px; height: 16px; background: var(--rule); flex: none; }

.dash-toolbar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px 16px;
  flex-wrap: wrap;
  margin: 0 0 16px;
  border-bottom: 1px solid var(--rule);
  min-width: 0;
}
.dash-tabs {
  display: inline-flex;
  align-items: center;
  gap: 16px;
  max-width: 100%;
  overflow-x: auto;
  scrollbar-width: none;
  -webkit-overflow-scrolling: touch;
}
.dash-tabs::-webkit-scrollbar { display: none; }
.dash-tab {
  padding: 0 0 9px;
  margin-bottom: -1px;
  border: 0;
  border-bottom: 2px solid transparent;
  background: transparent;
  color: var(--muted);
  font: 500 var(--fs-sm)/1.2 var(--sans);
  white-space: nowrap;
  flex: none;
  cursor: pointer;
  transition: color var(--t-fast), border-color var(--t-fast);
}
.dash-tab:hover { color: var(--ink); }
.dash-tab.active { color: var(--ink); font-weight: 600; border-bottom-color: var(--ink); }
.tab-cnt { font-weight: 400; color: var(--muted); }
.dash-controls { display: inline-flex; align-items: center; gap: 8px; padding-bottom: 6px; }
.dash-sort { min-width: 140px; width: auto; }
.view-toggle { display: inline-flex; align-items: center; gap: 2px; }
.vt-btn { display: grid; place-items: center; width: 26px; height: 26px; border: 0; border-radius: 6px; background: transparent; color: var(--muted); cursor: pointer; }
.vt-btn:hover { color: var(--ink); }
.vt-btn.active { background: var(--surface-2); color: var(--ink); }

.list-cards { display: grid; gap: 6px; }
.list-cards .card-main { flex-direction: row; align-items: center; flex-wrap: wrap; gap: 10px 20px; padding: 12px 14px; }
.list-cards .top { flex: 1 1 min(100%, 240px); min-height: 0; align-items: center; }
.list-cards .facts { margin: 0; width: 220px; max-width: 100%; flex: none; }
.list-cards .foot { flex: 1 1 min(100%, 220px); border-top: 0; padding-top: 0; }
@media (pointer: coarse) {
  .dash-tab { min-height: 44px; display: inline-flex; align-items: center; gap: 4px; padding: 0 2px; }
  .vt-btn { width: 44px; height: 44px; }
}

@media (min-width: 960px) {
  .desk-hide-switcher { display: none; }
}
@media (max-width: 720px) {
  .summary-sep { display: none; }
  .summary-bar { gap: 8px 16px; }
}
@media (prefers-reduced-motion: reduce) {
  .course-card, .next-arrow, .mastery-fill { transition: none; }
  .next:hover .next-arrow { transform: none; }
}
@media (max-width: 560px) {
  .lib-head { gap: 10px; margin-bottom: 14px; }
  .head-actions { width: 100%; }
  .dash-toolbar { flex-direction: column; align-items: stretch; gap: 6px; }
  .dash-tabs { width: 100%; gap: 14px; border-bottom: 1px solid var(--rule); }
  .dash-controls { justify-content: space-between; padding-bottom: 8px; width: 100%; }
  .dash-sort { flex: 1; min-width: 0; max-width: 180px; }
  .card-main { padding: 14px; gap: 12px; }
  .top { gap: 10px; }
  .list-cards .card-main { flex-direction: column; align-items: stretch; }
  .list-cards .facts { width: 100%; }
}
</style>
