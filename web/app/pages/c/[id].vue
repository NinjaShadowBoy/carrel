<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, toRef, watch } from 'vue'
import { useRoute } from 'vue-router'
import { useI18n } from 'vue-i18n'
import Icon from '~/components/Icon.vue'
import type { IconName } from '~/components/icons'
import LangToggle from '~/components/LangToggle.vue'
import OfflineKeep from '~/components/OfflineKeep.vue'
import CourseIcon from '~/components/CourseIcon.vue'
import PackageImportDialog from '~/components/PackageImportDialog.vue'
import { api, downloadUrl, exportUrl } from '~/api/client'
import type { CourseDetail } from '~/api/types'
import { provideCourse, useCourseStore } from '~/stores/course'
import { activeJobs, onChanged, onJob } from '~/stores/jobs'
import { applyAccent } from '~/lib/color'
import { onDevice } from '~/stores/app'
import { daysUntil, fmtDate, fmtNumber } from '~/lib/format'

const { t } = useI18n()
const route = useRoute()
const courseStore = useCourseStore()

const id = computed(() => String(route.params.id ?? ''))
const course = computed<CourseDetail | null>({
  get: () => courseStore.cached(id.value),
  set: (v) => {
    if (v) courseStore.setCourse(v)
  },
})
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
    tabsEl.value?.querySelector<HTMLElement>('[aria-current="page"]')?.scrollIntoView({ inline: 'nearest', block: 'nearest' })
    updateTabOverflow()
  })
}
watch(() => route.name, revealCurrentTab, { flush: 'post' })
watch(tabs, revealCurrentTab, { flush: 'post' })
onMounted(() => {
  updateTabOverflow()
  window.addEventListener('resize', updateTabOverflow, { passive: true })
  revealCurrentTab()
})
onBeforeUnmount(() => window.removeEventListener('resize', updateTabOverflow))
const running = computed(() => activeJobs.value.filter((j) => j.course === id.value).length)
const examDays = computed(() => (course.value?.exam_date ? daysUntil(course.value.exam_date) : null))

// ---------------------------------------------------------------- sharing
const shareOpen = ref(false)
/** Download the course, or only its exam questions, as a .carrel file. */
function share(kind: 'course' | 'exam') {
  shareOpen.value = false
  downloadUrl(exportUrl(id.value, kind))
}

// A .carrel file dropped on the course page goes into this course by default.
const importOpen = ref(false)
const importFile = ref<File | null>(null)
function drop(ev: DragEvent) {
  const f = ev.dataTransfer?.files?.[0]
  if (!f || !/\.carrel$/i.test(f.name)) return
  importFile.value = f
  importOpen.value = true
}
</script>

<template>
  <div class="course-scope" @dragover.prevent @drop.prevent="drop">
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
      <header class="c-head">
        <div class="c-head-inner">
          <CourseIcon :course="course ?? { title: id }" :size="44" />
          <div class="c-title">
            <h1>{{ course?.title ?? id }}</h1>
            <p v-if="course" class="c-meta">
              <span>{{ $t(`mode.${course.mode}`) }}</span>
              <template v-if="course.level">
                <span class="meta-sep" aria-hidden="true">·</span>
                <span>{{ course.level }}</span>
              </template>
              <template v-if="examDays !== null && examDays >= 0">
                <span class="meta-sep" aria-hidden="true">·</span>
                <span class="exam-chip" :title="fmtDate(course.exam_date, 'date')">
                  {{ $t('course.examOn', { date: fmtDate(course.exam_date, 'date') }) }} ({{ $t('home.examIn', examDays) }})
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
              <div><dt>{{ $t('home.mastery') }}</dt><dd class="num">{{ Math.round(course.stats.mastery * 100) }}<span class="muted">%</span></dd></div>
              <div><dt>{{ $t('home.due') }}</dt><dd class="num" :class="{ hot: course.stats.due > 0 }">{{ fmtNumber(course.stats.due) }}</dd></div>
              <div><dt>{{ $t('home.lessons') }}</dt><dd class="num">{{ course.stats.lessons_done }}<span class="muted">/{{ course.stats.lessons_planned }}</span></dd></div>
            </dl>
            <LangToggle />
            <UPopover v-if="!onDevice()" v-model:open="shareOpen">
              <UButton variant="ghost" size="sm" icon="i-lucide-share">{{ $t('share.menu') }}</UButton>
              <template #content>
                <div class="share-menu">
                  <UButton block variant="ghost" icon="i-lucide-package" @click="share('course')">{{ $t('share.course') }}</UButton>
                  <UButton block variant="ghost" icon="i-lucide-graduation-cap" @click="share('exam')">{{ $t('share.exam') }}</UButton>
                  <p class="small muted hint">{{ $t('share.hint') }}</p>
                </div>
              </template>
            </UPopover>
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
          >
            <Icon :name="tb.icon" />
            {{ tb.label }}
            <span v-if="tb.name === 'learn' && running" class="spin" :aria-label="$t('home.running', running)"></span>
            <span v-if="tb.name === 'practice' && course?.stats.due" class="badge num">{{ course.stats.due }}</span>
          </RouterLink>
        </nav>
      </header>
      <div class="page tab-page">
        <NuxtPage v-if="course" :key="id" />
        <div v-else class="space-y-4">
          <USkeleton class="h-24 w-full rounded-[10px]" />
          <USkeleton class="h-48 w-full rounded-[10px]" />
        </div>
      </div>
    </template>

    <PackageImportDialog v-if="!onDevice()" v-model:open="importOpen" :file="importFile" :course="id" @imported="reload" />
  </div>
</template>

<style scoped>
.c-head {
  position: relative;
  border-bottom: 1px solid var(--rule);
  background: linear-gradient(180deg, color-mix(in srgb, var(--primary) 3.6%, var(--bg)) 0%, var(--bg) 100%);
}
.c-head::before {
  content: "";
  position: absolute;
  inset: 0 0 auto 0;
  height: 2px;
  background: var(--course-deco);
  opacity: 0.6;
}
.c-head-inner { max-width: 1080px; margin: 0 auto; padding: 24px var(--gutter) 16px; display: flex; gap: 14px 18px; align-items: center; flex-wrap: wrap; }
.c-title { min-width: 0; flex: 1 1 320px; }
.c-title h1 { margin: 0 0 4px; font-size: clamp(1.3rem, 1.12rem + .75vw, 1.68rem); }
.c-meta { margin: 0; display: flex; flex-wrap: wrap; gap: 4px 8px; align-items: center; font-size: var(--fs-sm); color: var(--muted); }
.meta-sep { color: var(--faint); user-select: none; }
.exam-chip { color: var(--ink-2); font-weight: 500; }
.c-side { display: flex; align-items: center; gap: 16px; flex-wrap: wrap; }
.c-stats { display: flex; align-items: center; gap: 0; margin: 0; }
.c-stats > div { padding-right: 16px; }
.c-stats > div + div { padding-left: 16px; border-left: 1px solid var(--rule); }
.c-stats .ring { display: flex; }
.c-stats dt { font: 500 var(--fs-sm)/1.2 var(--sans); color: var(--muted); }
.c-stats dd { margin: 2px 0 0; font: 600 1.0625rem/1.2 var(--sans); }
.c-stats dd.hot { color: var(--primary); }
.share-menu { display: grid; gap: 4px; padding: 8px; width: min(280px, 84vw); }
.share-menu .hint { margin: 6px 6px 0; line-height: 1.4; }
.tabs { position: relative; max-width: 1080px; margin: 0 auto; padding: 0 var(--gutter); display: flex; gap: 4px; overflow-x: auto; scrollbar-width: none; scroll-behavior: smooth; }
.tabs::before, .tabs::after { content: ''; position: sticky; z-index: 2; top: 0; width: 18px; height: 100%; flex: 0 0 18px; pointer-events: none; opacity: 0; transition: opacity 160ms ease-out; }
.tabs::before { left: 0; margin-right: -18px; background: linear-gradient(90deg, var(--bg), transparent); }
.tabs::after { right: 0; margin-left: -18px; background: linear-gradient(270deg, var(--bg), transparent); }
.tabs.can-scroll-left::before, .tabs.can-scroll-right::after { opacity: 1; }
@media (prefers-reduced-motion: reduce) { .tabs { scroll-behavior: auto; } .tabs::before, .tabs::after, .tab { transition: none; } }
.tab {
  position: relative;
  display: inline-flex; align-items: center; gap: 6px; padding: 8px 11px 10px; white-space: nowrap; font-size: var(--fs-ui);
  color: var(--muted); text-decoration: none; border-bottom: 2px solid transparent; font-weight: 500; margin-bottom: -1px;
  border-radius: 7px 7px 0 0;
  transition: color var(--t-fast) var(--ease), background-color var(--t-fast) var(--ease), border-color var(--t) var(--ease);
}
/* flex: none: in the scrolling row, tabs would shrink and squash their icons */
.tab { flex: none; }
.tab .ico { width: 15px; height: 15px; flex: none; opacity: 0.78; transition: opacity var(--t-fast); }
@media (pointer: coarse) { .tab { padding: 12px 12px 12px; } }
.tab:hover { color: var(--ink); background: color-mix(in srgb, var(--surface-2) 70%, transparent); text-decoration: none; }
.tab:hover .ico { opacity: 1; }
.tab[aria-current="page"] { color: var(--ink); border-bottom-color: var(--primary); font-weight: 600; }
.tab[aria-current="page"] .ico { opacity: 1; color: var(--primary); }
.tab .spin { width: 11px; height: 11px; color: var(--primary); }
.badge { background: var(--primary); color: var(--primary-ink); border-radius: 999px; padding: 0 6px; font-size: 11px; line-height: 17px; font-weight: 600; }
.tab-page { padding-top: 26px; }
@media (max-width: 640px) {
  .c-side { width: 100%; justify-content: space-between; }
  .c-head-inner { padding-top: 18px; }
  .c-stats > div { padding-right: 12px; }
  .c-stats > div + div { padding-left: 12px; }
}
</style>
