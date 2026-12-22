<script setup lang="ts">
import { playCourseMorph } from '~/composables/useCourseMorph'
// #slice packages
import { downloadUrl, exportUrl } from '~/api/client'
// #end packages
// #slice notebook
import { downloadNotebookExport, type NotebookExportFormat } from '~/api/client'
// #end notebook
import { computed, nextTick, onBeforeUnmount, onMounted, ref, toRef, watch } from 'vue'
import { useRoute } from 'vue-router'
import { useI18n } from 'vue-i18n'
import Icon from '~/components/Icon.vue'
import type { IconName } from '~/components/icons'
import LangToggle from '~/components/LangToggle.vue'
import OfflineKeep from '~/components/OfflineKeep.vue'
import CourseIcon from '~/components/CourseIcon.vue'
// #slice packages
import PackageImportDialog from '~/components/PackageImportDialog.vue'
// #end packages
import { api } from '~/api/client'
import type { CourseDetail } from '~/api/types'
import { useLibraryStore } from '~/stores/library'
import { provideCourse, useCourseStore } from '~/stores/course'
import { useDataCacheStore } from '~/stores/cache'
import { activeJobs, onChanged, onJob } from '~/stores/jobs'
import { applyAccent } from '~/lib/color'
import { onDevice } from '~/stores/app'
import { reportError, toast } from '~/stores/toasts'
import { daysUntil, fmtDate } from '~/lib/format'

const { t } = useI18n()
const route = useRoute()
const courseStore = useCourseStore()
const cache = useDataCacheStore()

function prefetchTab(tabName: string) {
  const cid = id.value
  if (!cid) return
  if (tabName === 'learn') {
    void cache.swr(`course:${cid}:examSummary`, () => api.examSummary(cid)).catch(() => {})
    void cache.swr(`course:${cid}:records`, () => api.records(cid)).catch(() => {})
  } else if (tabName === 'practice') {
    void cache.swr(`course:${cid}:examSummary`, () => api.examSummary(cid)).catch(() => {})
  } else if (tabName === 'glossary') {
    void cache.swr(`course:${cid}:glossary`, () => api.glossary(cid)).catch(() => {})
  } else if (tabName === 'sources') {
    void cache.swr(`course:${cid}:resources`, () => api.resources(cid)).catch(() => {})
    void cache.swr(`course:${cid}:files`, () => api.files(cid)).catch(() => {})
  } else if (tabName === 'reference') {
    void cache.swr(`course:${cid}:references`, () => api.references(cid)).catch(() => {})
  }
}

const id = computed(() => String(route.params.id ?? ''))
const course = computed<CourseDetail | null>({
  get: () => courseStore.cached(id.value),
  set: (v) => {
    if (v) courseStore.setCourse(v)
  },
})
const libraryStore = useLibraryStore()
const headerCard = computed(() => course.value ?? libraryStore.cards.find(card => card.id === id.value))
const error = computed(() => courseStore.errorById[id.value] ?? null)

async function reload() {
  if (!id.value) return
  await courseStore.fetchCourse(id.value, true)
}

watch(
  id,
  (cid) => {
    if (cid) void courseStore.fetchCourse(cid, false)
  },
  { immediate: true },
)
watch(
  () => course.value?.color,
  (c) => applyAccent(c ?? null),
  { immediate: true },
)
onBeforeUnmount(() => applyAccent(null))

onChanged((e) => {
  if (e.course === id.value && ['course', 'syllabus', 'lesson', 'exam', 'materials'].includes(e.what)) void reload()
})
onJob((j, prev) => {
  if (j.course === id.value && prev && prev.status !== j.status) void reload()
})

provideCourse(id, course, reload)

const tabs = computed<{ name: string; label: string; icon: IconName }[]>(() => [
  { name: 'learn', label: t('tabs.learn'), icon: 'learn' },
  { name: 'practice', label: t('tabs.practice'), icon: 'practice' },
  { name: 'glossary', label: t('tabs.glossary'), icon: 'glossary' },
  { name: 'reference', label: t('tabs.reference'), icon: 'reference' },
  // Sources and course settings reshape the course: PC only.
  ...(onDevice()
    ? []
    : [
        { name: 'sources', label: t('tabs.sources'), icon: 'sources' as IconName },
        { name: 'course-settings', label: t('tabs.settings'), icon: 'settings' as IconName },
      ]),
])
const tabsEl = ref<HTMLElement | null>(null)
const canScrollLeft = ref(false)
const canScrollRight = ref(false)
function updateTabOverflow() {
  const el = tabsEl.value
  if (!el) return
  canScrollLeft.value = el.scrollLeft > 1
  canScrollRight.value = el.scrollLeft + el.clientWidth < el.scrollWidth - 1
}
function revealCurrentTab() {
  nextTick(() => {
    tabsEl.value?.querySelector<HTMLElement>('[aria-current="page"]')?.scrollIntoView({ inline: 'nearest', block: 'nearest', behavior: 'instant' })
    updateTabOverflow()
  })
}
watch(() => route.name, revealCurrentTab, { flush: 'post' })
watch(tabs, revealCurrentTab, { flush: 'post' })
onMounted(() => {
  playCourseMorph(id.value)
  updateTabOverflow()
  window.addEventListener('resize', updateTabOverflow, { passive: true })
  revealCurrentTab()
})
onBeforeUnmount(() => window.removeEventListener('resize', updateTabOverflow))
const running = computed(() => activeJobs.value.filter((j) => j.course === id.value).length)
const examDays = computed(() => (course.value?.exam_date ? daysUntil(course.value.exam_date) : null))

// ---------------------------------------------------------------- sharing
// #slice packages
const shareOpen = ref(false)
// #end packages
// #slice notebook
const notebookOpen = ref(false)
const exportingNotebook = ref<NotebookExportFormat | null>(null)
// #end notebook
// #slice packages
/** Download the course, or only its exam questions, as a .carrel file. */
function share(kind: 'course' | 'exam') {
  shareOpen.value = false
  downloadUrl(exportUrl(id.value, kind))
}
// #end packages
// #slice notebook
async function exportNotebook(format: NotebookExportFormat) {
  if (exportingNotebook.value) return
  exportingNotebook.value = format
  try {
    const file = await downloadNotebookExport(id.value, format)
    notebookOpen.value = false
    toast({ kind: 'ok', title: t('share.notebook.done', { file }) })
  } catch (e) {
    reportError(e, t('share.notebook.failed'))
  } finally {
    exportingNotebook.value = null
  }
}
// #end notebook

// #slice packages
// A .carrel file dropped on the course page goes into this course by default.
const importOpen = ref(false)
const importFile = ref<File | null>(null)
function drop(ev: DragEvent) {
  const f = ev.dataTransfer?.files?.[0]
  if (!f || !/\.carrel$/i.test(f.name)) return
  importFile.value = f
  importOpen.value = true
}
// #end packages
const fileEvents = {
  // #slice packages
  dragover: (e: DragEvent) => e.preventDefault(),
  drop: (e: DragEvent) => { e.preventDefault(); drop(e) },
  // #end packages
}
</script>

<template>
  <div class="course-scope" v-on="fileEvents">
    <div v-if="error && !course" class="page narrow">
      <UAlert color="error" icon="i-lucide-circle-alert" class="my-3.5" role="alert" :description="error" />
      <UButton to="/">{{ $t('common.backHome') }}</UButton>
    </div>

    <template v-else-if="route.meta.bare">
      <NuxtPage v-if="course" :key="id" />
      <div v-else class="page narrow space-y-3">
        <USkeleton class="h-8 w-2/3" />
        <USkeleton class="h-4 w-full" />
        <USkeleton class="h-4 w-5/6" />
      </div>
    </template>

    <template v-else>
      <header class="c-head" :data-morph-shell="id">
        <div class="c-head-inner">
          <span class="c-icon-wrap" :data-morph-icon="id">
            <CourseIcon :course="headerCard ?? { title: id }" :size="48" />
          </span>
          <div class="c-title">
            <h1 :data-morph-title="id">{{ headerCard?.title ?? id }}</h1>
            <p v-if="course" class="c-meta">
              <span>{{ $t(`mode.${course.mode}`) }}</span>
              <template v-if="course.level && course.level.length <= 40">
                <span class="meta-sep" aria-hidden="true">·</span>
                <span>{{ course.level }}</span>
              </template>
              <template v-if="examDays !== null && examDays >= 0">
                <span class="meta-sep" aria-hidden="true">·</span>
                <span class="exam-chip" :title="fmtDate(course.exam_date, 'date')">
                  {{ $t('home.examIn', examDays) }}
                </span>
              </template>
              <template v-if="course.restricted">
                <span class="meta-sep" aria-hidden="true">·</span>
                <span>{{ $t('home.restricted') }}</span>
              </template>
            </p>
          </div>
          <div v-if="course" class="c-side">
            <dl class="c-stats">
              <div>
                <dt>{{ $t('home.mastery') }}</dt>
                <dd class="num">{{ Math.round(course.stats.mastery * 100) }}<span class="muted">%</span></dd>
                <UProgress size="xs" aria-hidden="true" :model-value="course.stats.mastery * 100" />
              </div>
              <div>
                <dt>{{ $t('home.lessons') }}</dt>
                <dd class="num">{{ course.stats.lessons_done }}<span class="muted">/{{ course.stats.lessons_planned }}</span></dd>
                <UProgress size="xs" aria-hidden="true" :model-value="course.stats.lessons_done" :max="course.stats.lessons_planned || 1" />
              </div>
            </dl>
            <LangToggle />
            <!-- #slice notebook -->
            <UPopover v-if="!onDevice() && !course.restricted" v-model:open="notebookOpen">
              <UButton class="c-action" variant="ghost" size="sm" :aria-label="$t('share.notebook.title')" :title="$t('share.notebook.title')">
                <template #leading>
                  <img src="/icons/notebooklm.svg" alt="" aria-hidden="true" class="nb-logo" width="16" height="16" />
                </template>
                <span>{{ $t('share.notebook.title') }}</span>
              </UButton>
              <template #content>
                <div class="share-menu">
                  <p class="nb-head">
                    <img src="/icons/notebooklm.svg" alt="" aria-hidden="true" class="nb-logo" width="16" height="16" />
                    <span>{{ $t('share.notebook.export') }}</span>
                  </p>
                  <UButton block variant="soft" color="primary" icon="i-lucide-download" :loading="exportingNotebook === 'txt'" :disabled="!!exportingNotebook" @click="exportNotebook('txt')">{{ $t('share.notebook.btnTxt') }}</UButton>
                  <UButton block variant="ghost" icon="i-lucide-file-text" :loading="exportingNotebook === 'md'" :disabled="!!exportingNotebook" @click="exportNotebook('md')">{{ $t('share.notebook.btnMd') }}</UButton>
                  <p class="small muted hint">{{ $t('share.notebook.hint') }}</p>
                </div>
              </template>
            </UPopover>
            <!-- #end notebook -->
            <!-- #slice packages -->
            <UPopover v-if="!onDevice()" v-model:open="shareOpen">
              <UButton class="c-action" variant="ghost" size="sm" icon="i-lucide-share" :aria-label="$t('share.menu')" :title="$t('share.menu')"><span>{{ $t('share.menu') }}</span></UButton>
              <template #content>
                <div class="share-menu">
                  <UButton block variant="ghost" icon="i-lucide-package" @click="share('course')">{{ $t('share.course') }}</UButton>
                  <UButton block variant="ghost" icon="i-lucide-graduation-cap" @click="share('exam')">{{ $t('share.exam') }}</UButton>
                  <p class="small muted hint">{{ $t('share.hint') }}</p>
                </div>
              </template>
            </UPopover>
            <!-- #end packages -->
            <OfflineKeep v-if="onDevice()" :course="id" />
          </div>
        </div>
        <nav ref="tabsEl" class="tabs" :class="{ 'can-scroll-left': canScrollLeft, 'can-scroll-right': canScrollRight }" :aria-label="$t('course.sections')" @scroll.passive="updateTabOverflow" @focusin="(event) => (event.target as HTMLElement).scrollIntoView({ inline: 'nearest', block: 'nearest' })">
          <RouterLink
            v-for="tb in tabs"
            :key="tb.name"
            :to="{ name: tb.name, params: { id } }"
            class="tab"
            :aria-current="route.name === tb.name ? 'page' : undefined"
            @pointerdown="prefetchTab(tb.name)"
            @mouseenter="prefetchTab(tb.name)"
            @focusin="prefetchTab(tb.name)"
          >
            <Icon :name="tb.icon" />
            {{ tb.label }}
            <span v-if="tb.name === 'learn' && running" class="spin" :aria-label="$t('home.running', running)"></span>
            <span v-if="tb.name === 'practice' && course?.stats.due" class="badge num">{{ course.stats.due }}</span>
          </RouterLink>
        </nav>
      </header>
      <div class="page tab-page">
        <NuxtPage v-if="course" :key="id" :keepalive="{ max: 8 }" :transition="{ name: 'crl-tab' }" />
        <div v-else class="space-y-4">
          <USkeleton class="h-24 w-full rounded-[10px]" />
          <USkeleton class="h-48 w-full rounded-[10px]" />
        </div>
      </div>
    </template>

    <!-- #slice packages -->
    <PackageImportDialog v-if="!onDevice()" v-model:open="importOpen" :file="importFile" :course="id" @imported="reload" />
    <!-- #end packages -->
  </div>
</template>

<style scoped>
.c-head {
  position: relative;
  border-bottom: 1px solid var(--rule);
  background: var(--surface);
  container-type: inline-size;
}
.c-head-inner { max-width: 1080px; margin: 0 auto; padding: 26px var(--gutter) 20px; display: flex; gap: 14px 16px; align-items: center; flex-wrap: wrap; }
.c-icon-wrap { display: inline-flex; flex: none; }
.c-title { min-width: 0; flex: 1 1 200px; }
.c-title h1 { margin: 0 0 4px; font-size: var(--fs-h1); text-wrap: balance; overflow-wrap: anywhere; }
.c-meta { margin: 0; display: flex; flex-wrap: wrap; gap: 4px 8px; align-items: center; font-size: var(--fs-sm); color: var(--muted); }
.meta-sep { color: var(--faint); user-select: none; }
.exam-chip { color: var(--ink-2); font-weight: 500; }
.c-side { display: flex; align-items: center; gap: 10px 6px; flex-wrap: wrap; }
.c-stats { display: flex; align-items: center; flex-wrap: wrap; gap: 16px; margin: 0 14px 0 0; min-width: 0; }
.c-stats > div { display: grid; gap: 5px; min-width: 68px; }
.c-stats dt { font: 500 var(--fs-xs)/1.2 var(--sans); color: var(--muted); }
.c-stats dd { margin: 0; font: 600 1.0625rem/1.1 var(--sans); }
.c-stats dd span { font-size: var(--fs-ui); font-weight: 500; }
.share-menu { display: grid; gap: 4px; padding: 8px; width: min(280px, 84vw); }
.share-menu .hint { margin: 6px 6px 0; line-height: 1.4; }
.nb-logo { width: 16px; height: 16px; flex: none; display: block; }
.nb-head { display: flex; align-items: center; gap: 8px; margin: 2px 6px 6px; font-weight: 600; font-size: var(--fs-ui); color: var(--ink); }
.tabs { position: relative; max-width: 1080px; margin: 0 auto; padding: 0 var(--gutter); display: flex; gap: 4px; overflow-x: auto; scrollbar-width: none; scroll-behavior: smooth; }
.tabs::before, .tabs::after { content: ''; position: sticky; z-index: 2; top: 0; width: 18px; align-self: stretch; flex: 0 0 18px; pointer-events: none; opacity: 0; transition: opacity 160ms ease-out; }
.tabs::before { left: 0; margin-right: -18px; background: linear-gradient(90deg, var(--surface), transparent); }
.tabs::after { right: 0; margin-left: -18px; background: linear-gradient(270deg, var(--surface), transparent); }
.tabs.can-scroll-left::before, .tabs.can-scroll-right::after { opacity: 1; }
@media (prefers-reduced-motion: reduce) { .tabs { scroll-behavior: auto; } .tabs::before, .tabs::after, .tab { transition: none; } }
.tab {
  position: relative;
  display: inline-flex; align-items: center; gap: 6px; padding: 10px 12px 12px; white-space: nowrap; font-size: var(--fs-ui);
  color: var(--muted); text-decoration: none; border-bottom: 2px solid transparent; font-weight: 500; outline-offset: -3px;
  border-radius: 7px 7px 0 0;
  transition: color var(--t-fast) var(--ease), background-color var(--t-fast) var(--ease), border-color var(--t) var(--ease);
}
/* flex: none: in the scrolling row, tabs would shrink and squash their icons */
.tab { flex: none; }
.tab .ico { width: 15px; height: 15px; flex: none; opacity: 0.78; transition: opacity var(--t-fast); }
@media (pointer: coarse) { .tab { padding: 12px 12px 12px; } }
.tab:hover { color: var(--ink); background: color-mix(in srgb, var(--surface-2) 70%, transparent); text-decoration: none; }
.tab:hover .ico { opacity: 1; }
.tab[aria-current="page"] { color: var(--ink); background: linear-gradient(transparent, var(--primary-soft)); border-bottom-color: var(--primary); font-weight: 600; }
.tab[aria-current="page"] .ico { opacity: 1; color: var(--primary); }
.tab .spin { width: 11px; height: 11px; color: var(--primary); }
.badge { background: var(--primary); color: var(--primary-ink); border-radius: 999px; padding: 0 6px; font-size: 11px; line-height: 17px; font-weight: 600; }
.tab-page { padding-top: 26px; }
@container (max-width: 900px) {
  .c-action > span { display: none; }
  .c-action { width: 38px; min-height: 38px; justify-content: center; }
}
@container (max-width: 720px) {
  .c-head-inner { padding: 18px var(--gutter) 12px; gap: 14px 12px; }
  .c-side { width: 100%; }
  .c-stats { margin-right: auto; }
  .c-stats > div { min-width: 56px; gap: 4px; }
  .c-title { flex-basis: 0; }
}
@container (max-width: 460px) {
  .c-side:has(.lang-toggle) .c-stats { flex-basis: 100%; }
  .c-side :deep(.lang-toggle) { margin-right: auto; }
  .c-action { width: 42px; min-height: 42px; }
}
</style>
