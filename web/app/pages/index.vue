<script setup lang="ts">
definePageMeta({ name: 'home' })
import { computed, onMounted, ref } from 'vue'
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
import { daysUntil, fmtDate, fmtNumber, fmtPct } from '~/lib/format'

applyAccent(null)

// ---------------------------------------------------------------- shared packages
const pkgOpen = ref(false)
const pkgFile = ref<File | null>(null)
const pkgPending = ref<PendingPackage | null>(null)
const pending = ref<PendingPackage[]>([])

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
function pick(ev: Event) {
  const input = ev.target as HTMLInputElement
  openFile(input.files?.[0])
  input.value = ''
}
function drop(ev: DragEvent) {
  openFile(ev.dataTransfer?.files?.[0])
}
function imported() {
  void loadCourses()
  void loadPending()
}
onMounted(() => {
  void loadCourses()
  void loadPending()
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

const cards = computed(() => [...library.cards].sort((a, b) => a.title.localeCompare(b.title)))
const totalDue = computed(() => library.cards.reduce((s, c) => s + (c.stats?.due ?? 0), 0))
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
</script>

<template>
  <div class="page" @dragover.prevent @drop.prevent="drop">
    <header class="lib-head">
      <div>
        <h1>{{ app.info?.library?.name ?? 'Carrel' }}</h1>
        <p class="muted small mono path">{{ app.info?.library?.path }}</p>
      </div>
      <div class="head-side">
        <p v-if="library.cards.length" class="due-line">
          <span class="big num">{{ fmtNumber(totalDue) }}</span>
          <span class="muted">{{ $t('home.dueAcross', totalDue) }}</span>
        </p>
        <div v-if="!onDevice()" class="row">
          <UButton as="label" variant="ghost" size="xs" icon="i-lucide-upload">
            {{ $t('pkg.importButton') }}
            <input type="file" accept=".carrel" class="sr-only" @change="pick" />
          </UButton>
          <UButton to="/library" variant="ghost" size="xs">{{ $t('home.switchLibrary') }}</UButton>
          <UButton to="/new" color="primary" variant="solid" icon="i-lucide-plus">{{ $t('home.newCourse') }}</UButton>
        </div>
      </div>
    </header>

    <p v-if="!onDevice()" class="small muted drop-hint">{{ $t('pkg.dropHint') }}</p>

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
        </li>
      </ul>
    </section>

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

    <UEmpty v-else-if="!cards.length" icon="i-lucide-library-big" :title="$t('home.emptyTitle')" :description="$t('home.emptyBody')">
      <template v-if="!onDevice()" #actions>
        <UButton to="/new" color="primary" variant="solid" icon="i-lucide-plus">{{ $t('home.newCourse') }}</UButton>
      </template>
    </UEmpty>

    <ul v-else class="grid-cards shelf">
      <li v-for="c in cards" :key="c.id" class="course-card accent-scope" :style="accentStyle(c.color)">
        <div class="card-main">
          <div class="top">
            <CourseIcon :course="c" :size="36" />
            <div class="titles">
              <p v-if="!dup(c)" class="short">{{ c.short || c.id }}</p>
              <h2 class="title">
                <RouterLink :to="{ name: 'learn', params: { id: c.id } }" class="stretched">{{ c.title }}</RouterLink>
              </h2>
            </div>
            <p class="mastery num text-sm font-medium text-muted">{{ $t('home.mastery') }} {{ fmtPct(c.stats?.mastery ?? 0) }}</p>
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
            <div v-if="c.stats?.last_score != null">
              <dt>{{ $t('home.lastScore') }}</dt>
              <dd class="num">{{ fmtNumber(c.stats.last_score, 1) }}<span class="muted">/20</span></dd>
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
              <p class="mb-2 text-sm font-medium text-muted">{{ $t('home.next') }}</p>
              <span class="nt"><Tx :t="c.next_lesson.title" :lang="app.info?.settings.ui_lang" no-tag /></span>
            </RouterLink>
            <span v-else class="small muted">{{ c.stats?.lessons_planned ? $t('home.allDone') : $t('home.notPlanned') }}</span>
            <div class="badges">
              <UBadge v-if="running(c)" color="primary">
                <span class="spin" style="width: 10px; height: 10px"></span>{{ $t('home.running', running(c)) }}
              </UBadge>
              <UBadge v-if="c.new_materials" color="primary">{{ $t('home.newFiles', c.new_materials) }}</UBadge>
              <UBadge v-if="c.restricted" color="neutral" variant="outline">{{ $t('home.restricted') }}</UBadge>
              <UBadge
                v-if="examIn(c) !== null && examIn(c)! >= 0"
                :color="examIn(c)! <= 14 ? 'warning' : 'neutral'"
                :title="fmtDate(c.exam_date, 'date')"
              >
                {{ $t('home.examIn', examIn(c)!) }}
              </UBadge>
              <UBadge v-if="showPace(c)" color="neutral" variant="soft" :title="$t('pacing.title')">
                ~{{ c.daily_target!.minutes_today }} min/d
              </UBadge>
              <span class="langs small muted">{{ c.languages.map((l) => l.toUpperCase()).join(' · ') }}</span>
            </div>
          </div>
        </div>
      </li>
    </ul>

    <PackageImportDialog v-if="!onDevice()" v-model:open="pkgOpen" :file="pkgFile" :pending="pkgPending" @imported="imported" />
  </div>
</template>

<style scoped>
.lib-head { display: flex; justify-content: space-between; align-items: flex-end; gap: 16px; flex-wrap: wrap; margin: 12px 0 22px; }
.lib-head h1 { margin-bottom: 2px; }
.path { margin: 0; word-break: break-all; color: var(--muted); }
.drop-hint { margin: -18px 0 22px; }
.shared { border: 1px solid var(--rule); border-radius: var(--radius-l); background: var(--surface); padding: 16px; margin: 0 0 24px; }
.shared h3 { margin: 0 0 4px; font-size: 1rem; }
.shared ul { list-style: none; margin: 12px 0 0; padding: 0; display: grid; gap: 10px; }
.shared li { display: flex; align-items: center; gap: 12px; flex-wrap: wrap; }
.shared .pi { display: flex; flex-direction: column; min-width: 0; flex: 1; }
.shared .nm { font-weight: 500; overflow-wrap: anywhere; }
.shared .err { color: var(--bad); }

.head-side { display: flex; flex-direction: column; align-items: flex-end; gap: 10px; }
.due-line { margin: 0; display: flex; align-items: baseline; gap: 6px; font-size: var(--fs-sm); }
.due-line .big { font: 650 1.35rem/1 var(--sans); }
.shelf { list-style: none; margin: 0; padding: 0; }
.course-card {
  position: relative; display: flex;
  background: var(--surface); border: 1px solid var(--rule); border-radius: var(--radius-l);
  transition: border-color var(--t-fast) var(--ease), transform var(--t-fast) var(--ease);
}
.course-card:hover { border-color: color-mix(in srgb, var(--primary) 38%, var(--rule-strong)); transform: translateY(-1px); }
.course-card:focus-within { outline: 2px solid var(--primary); outline-offset: 2px; }
.card-main { flex: 1; min-width: 0; padding: 16px; display: flex; flex-direction: column; gap: 14px; }
.top { display: flex; gap: 12px; justify-content: space-between; align-items: flex-start; min-height: 46px; }
.mastery { margin: 0; white-space: nowrap; }
.titles { min-width: 0; flex: 1; }
.short { display: inline-flex; align-items: center; gap: 6px; margin: 0 0 6px; font: 600 11px/1 var(--sans); color: var(--muted); }
.title { margin: 0; font-size: 1.02rem; line-height: 1.3; }
.title a { color: var(--ink); text-decoration: none; }
.stretched::after { content: ""; position: absolute; inset: 0; z-index: 0; border-radius: inherit; }
.stretched:focus-visible { outline: none; }
.facts { display: flex; gap: 20px; margin: auto 0 0; padding-top: 2px; }
.facts dt { font: 500 11px/1.3 var(--sans); color: var(--muted); }
.facts dd { margin: 0; font: 600 1.05rem/1.25 var(--sans); }
.facts dd.hot { color: var(--primary); }
.foot { display: flex; flex-direction: column; gap: 10px; padding-top: 12px; border-top: 1px solid var(--rule); }
.next { position: relative; z-index: 1; text-decoration: none; color: var(--ink); display: block; }
.nt { font-size: var(--fs-ui); font-weight: 500; }
.next:hover .nt { color: var(--primary); }
.badges { display: flex; gap: 6px; flex-wrap: wrap; align-items: center; position: relative; z-index: 1; }
.langs { margin-left: auto; }
@media (prefers-reduced-motion: reduce) { .course-card { transition: none; } .course-card:hover { transform: none; } }
@media (max-width: 560px) {
  .head-side { align-items: flex-start; }
  .lib-head { align-items: stretch; gap: 12px; margin-bottom: 18px; }
  .head-side, .head-side > .row { width: 100%; }
  .head-side > .row { display: flex; flex-wrap: wrap; gap: 6px; }
  .head-side > .row > :last-child { margin-left: auto; }
  .card-main { padding: 14px; gap: 12px; }
  .top { gap: 8px; }
  .facts { gap: 14px; flex-wrap: wrap; }
}
</style>
