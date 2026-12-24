<script setup lang="ts">
// Review (port of v1 reviewView): score, confident errors, relearn, items with
// marking scheme, contest. Adds live grading state, "Grade now" and scan upload.
import ButlerNote from '~/components/ButlerNote.vue'
import { computed, onBeforeUnmount, onMounted, ref } from 'vue'
import { useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import ItemReview from '~/components/exam/ItemReview.vue'
import ScanCamera from '~/components/exam/ScanCamera.vue'
import Icon from '~/components/Icon.vue'
import JobButton from '~/components/JobButton.vue'
import JobLog from '~/components/JobLog.vue'
import LoadingState from '~/components/ui/LoadingState.vue'
import { api } from '~/api/client'
import type { Attempt, Job } from '~/api/types'
import { itemDone, itemRatio } from '~/components/exam/common'
import { useCourse } from '~/stores/course'
import { findActiveJob, jobList, trackJob } from '~/stores/jobs'
import { app } from '~/stores/app'
import { reportError, toast } from '~/stores/toasts'
import { fmtDate, fmtNumber } from '~/lib/format'
import { shrinkImage } from '~/lib/image'
import { arrayMove, usePointerSort } from '~/composables/usePointerSort'

const props = defineProps<{ attempt: Attempt }>()
const emit = defineEmits<{ update: [a: Attempt]; reload: [] }>()
const { t } = useI18n()
const router = useRouter()
const ctx = useCourse()
const id = computed(() => ctx.id.value)
const a = computed(() => props.attempt)

const sc = computed(() => a.value.score ?? { pts: 0, max: 0, on20: 0, pending_items: 0 })
const dur = computed(() =>
  a.value.started && a.value.finished ? Math.round((new Date(a.value.finished).getTime() - new Date(a.value.started).getTime()) / 60000) : null,
)
const weak = computed(() => a.value.items.filter((it) => itemDone(it) && itemRatio(it) < 0.8))
const confErr = computed(() => a.value.items.filter((it) => itemDone(it) && itemRatio(it) < 0.5 && it.answer?.confidence === 'sure'))
const gradeErrors = computed(() => a.value.items.filter((it) => it.grading?.status === 'error'))
const gradeJob = computed<Job | undefined>(() =>
  findActiveJob('exam.grade', id.value, (j) => j.params?.attempt === a.value.id),
)
const lastGradeJob = computed<Job | undefined>(() =>
  jobList.value.find((j) => j.type === 'exam.grade' && j.course === id.value && j.params?.attempt === a.value.id),
)

async function grade() {
  try {
    trackJob(await api.grade(id.value, a.value.id))
  } catch (e) {
    reportError(e)
  }
}

const relearning = ref(false)
async function relearn() {
  relearning.value = true
  try {
    const r = await api.createAttempt(id.value, { kind: 'relearn', from: a.value.id, lang: a.value.lang })
    await router.push({ name: 'attempt', params: { id: id.value, aid: r.id } })
  } catch (e) {
    reportError(e)
  } finally {
    relearning.value = false
  }
}

async function contest(n: number, note: string) {
  try {
    emit('update', await api.contest(id.value, a.value.id, n, note))
    toast({ kind: 'info', title: t('exam.contestSent') })
  } catch (e) {
    reportError(e)
  }
}

// scans: pages in answer order. The live camera adds one page per shot
// (desktop and mobile); "Add files" picks several from the gallery. Photos
// are shrunk before upload (lib/image.ts).
interface Page {
  key: number
  file: File
  /** object URL of the thumbnail; '' for a PDF */
  thumb: string
}
const pages = ref<Page[]>([])
const files = computed(() => pages.value.map((p) => p.file))
const cameraOpen = ref(false)
const preparing = ref(0)
const uploaded = ref<string[]>([])
const uploading = ref(false)
const dragging = ref(false)
let pageKey = 0

async function addFiles(list: File[]) {
  const ok = list.filter((f) => /^image\//.test(f.type) || f.type === 'application/pdf')
  preparing.value += ok.length
  for (const f of ok) {
    try {
      const file = await shrinkImage(f)
      pages.value.push({ key: ++pageKey, file, thumb: file.type.startsWith('image/') ? URL.createObjectURL(file) : '' })
    } catch (e) {
      reportError(e)
    } finally {
      preparing.value--
    }
  }
}
function pick(ev: Event) {
  const input = ev.target as HTMLInputElement
  void addFiles(Array.from(input.files ?? []))
  input.value = ''
}
function onShot(file: File) {
  void addFiles([file])
}
function drop(ev: DragEvent) {
  dragging.value = false
  void addFiles(Array.from(ev.dataTransfer?.files ?? []))
}
function removePage(i: number) {
  const [p] = pages.value.splice(i, 1)
  if (p?.thumb) URL.revokeObjectURL(p.thumb)
}
function movePage(i: number, d: number) {
  const j = i + d
  if (j < 0 || j >= pages.value.length) return
  pages.value = arrayMove(pages.value, i, j)
}
const pagesGridEl = ref<HTMLElement | null>(null)
const { startDrag: startPageDrag } = usePointerSort({
  getContainer: () => pagesGridEl.value,
  mode: 'grid',
  disabled: () => pages.value.length <= 1,
  onDrop: ({ from, to }) => {
    pages.value = arrayMove(pages.value, from, to)
  },
})
function onPageKeydown(ev: KeyboardEvent, i: number) {
  if (!ev.altKey) return
  if (ev.key === 'ArrowLeft' || ev.key === 'ArrowUp') {
    ev.preventDefault()
    movePage(i, -1)
  } else if (ev.key === 'ArrowRight' || ev.key === 'ArrowDown') {
    ev.preventDefault()
    movePage(i, 1)
  }
}
onBeforeUnmount(() => pages.value.forEach((p) => p.thumb && URL.revokeObjectURL(p.thumb)))

async function loadScans() {
  if (a.value.mode !== 'paper') return
  try {
    const r = await api.listScans(id.value, a.value.id)
    uploaded.value = r.files
  } catch {
    /* ignore if no scans yet */
  }
}
onMounted(loadScans)

async function removeUploadedScan(file: string) {
  const prev = [...uploaded.value]
  uploaded.value = uploaded.value.filter((f) => f !== file)
  try {
    const res = await api.deleteScan(id.value, a.value.id, file)
    if (!res.already_deleted) toast({ kind: 'ok', title: t('lifecycle.deletedToast', { label: file }) })
  } catch (e) {
    uploaded.value = prev
    reportError(e)
  }
}

async function upload() {
  if (!pages.value.length) return
  uploading.value = true
  try {
    // page-01, page-02... after the highest existing page number so deleting
    // an earlier page never causes a filename collision.
    const maxExisting = uploaded.value.reduce((max, name) => {
      const m = /^page-(\d+)\b/i.exec(name)
      return m ? Math.max(max, Number.parseInt(m[1]!, 10)) : max
    }, 0)
    const named = pages.value.map((p, i) => {
      const ext = (p.file.name.match(/\.[^.]+$/)?.[0] ?? (p.file.type === 'application/pdf' ? '.pdf' : '.jpg')).toLowerCase()
      return new File([p.file], `page-${String(maxExisting + i + 1).padStart(2, '0')}${ext}`, { type: p.file.type })
    })
    const r = await api.uploadScans(id.value, a.value.id, named)
    uploaded.value = [...uploaded.value, ...r.files]
    pages.value.forEach((p) => p.thumb && URL.revokeObjectURL(p.thumb))
    pages.value = []
    toast({ kind: 'ok', title: t('exam.scansUploaded', r.files.length) })
  } catch (e) {
    reportError(e, t('exam.uploadFailed'))
  } finally {
    uploading.value = false
  }
}
const backTo = computed(() => (a.value.kind === 'lesson' ? null : { name: 'practice', params: { id: id.value } }))
</script>

<template>
  <div class="review">
    <header class="r-head">
      <h1 class="score num" :class="{ pending: a.status !== 'graded' && sc.pts === 0 }">
        <template v-if="a.status === 'graded'">{{ fmtNumber(sc.on20, 1) }}<span class="over">/20</span></template>
        <template v-else-if="sc.pts === 0">{{ $t('ux.gradingInProgress') }}</template>
        <template v-else>{{ $t('exam.soFar', { pts: fmtNumber(sc.pts, 1), max: fmtNumber(sc.max, 1) }) }}</template>
      </h1>
      <div v-if="a.status === 'graded'" class="score-bar" aria-hidden="true">
        <span
          class="score-bar-fill"
          :class="sc.on20 >= 14 ? 'ok' : sc.on20 >= 10 ? 'warn' : 'bad'"
          :style="{ width: `${Math.max(0, Math.min(100, (sc.on20 / 20) * 100))}%` }"
        ></span>
      </div>
      <p class="muted">
        {{ fmtDate(a.created) }} · {{ $t('exam.questionsCount', a.items.length) }} ·
        {{ $t('exam.duration', { used: dur ?? '?', limit: a.limit_min }) }}
      </p>
    </header>

    <ButlerNote
      v-if="a.status === 'graded'"
      class="my-4"
      :act="sc.on20 >= 14 ? 'cheer' : sc.on20 >= 10 ? 'greet' : 'comfort'"
      :says="$t(sc.on20 >= 14 ? 'butler.score.high' : sc.on20 >= 10 ? 'butler.score.fair' : 'butler.score.low')"
    />
    <ButlerNote v-else-if="gradeJob?.status === 'running'" class="my-4" act="grade" :says="$t('butler.work.grade')" />

    <!-- grading state -->
    <UAlert
      v-if="a.status === 'submitted'"
      :color="gradeJob ? 'info' : 'warning'"
      :icon="gradeJob ? undefined : 'i-lucide-hourglass'"
      orientation="horizontal"
      class="my-3.5"
    >
      <template #description>
        <template v-if="gradeJob">
          <LoadingState class="gstate" :label="gradeJob.status === 'queued' ? $t('exam.gradeQueued') : $t('exam.gradingLive')" :since="gradeJob.started ?? gradeJob.created" />
          <JobLog :job="gradeJob" compact :tail="5" />
        </template>
        <template v-else>
          <p class="m-0 text-default">
            {{ $t('exam.pendingItems', sc.pending_items ?? 0) }}
            <template v-if="a.needs_transcription"> {{ $t('exam.needsTranscription') }}</template>
          </p>
          <p v-if="lastGradeJob?.status === 'failed'" class="small mt-1.5 mb-0 text-error">{{ $t('exam.lastGradeFailed') }} {{ lastGradeJob.error }}</p>
          <p v-else-if="!app.info?.settings.auto_grade" class="small muted mt-1.5 mb-0">{{ $t('exam.autoGradeOff') }}</p>
        </template>
      </template>
      <template v-if="!gradeJob" #actions>
        <JobButton :job="null" :label="$t('exam.gradeNow')" variant="primary" icon="check" @start="grade" />
      </template>
    </UAlert>

    <!-- paper scans -->
    <section v-if="a.mode === 'paper' && a.needs_transcription" class="scans sheet noprint" aria-labelledby="scans-h">
      <h2 id="scans-h">{{ $t('exam.scansTitle') }}</h2>
      <p class="small muted">{{ $t('exam.scansHint') }}</p>
      <!-- camera on every pointer type: live capture when the browser allows
           it, native camera app as fallback; gallery and drop zone alongside -->
      <div class="pick-row">
        <button type="button" class="pick primary" @click="cameraOpen = !cameraOpen">
          <UIcon name="i-lucide-camera" />
          <span>{{ pages.length ? $t('exam.takeAnotherPhoto') : $t('exam.takePhoto') }}</span>
        </button>
        <label class="pick">
          <UIcon name="i-lucide-images" />
          <span>{{ $t('exam.addFiles') }}</span>
          <input type="file" accept="image/*,application/pdf" multiple class="sr-only" @change="pick" />
        </label>
      </div>
      <ScanCamera v-if="cameraOpen" @shot="onShot" @close="cameraOpen = false" />
      <label
        class="drop"
        :class="{ over: dragging }"
        @dragover.prevent="dragging = true"
        @dragleave="dragging = false"
        @drop.prevent="drop"
      >
        <Icon name="upload" />
        <span>{{ $t('exam.dropScans') }}</span>
        <input type="file" accept="image/*,application/pdf" multiple class="sr-only" @change="pick" />
      </label>
      <p v-if="preparing" class="small muted" role="status">{{ $t('exam.preparingPages', preparing) }}</p>
      <ol v-if="pages.length" ref="pagesGridEl" class="pages" :aria-label="$t('exam.pagesToSend')">
        <li
          v-for="(p, i) in pages"
          :key="p.key"
          data-sort-item
          class="page-card"
          tabindex="0"
          @pointerdown="startPageDrag($event, i, false)"
          @keydown="onPageKeydown($event, i)"
        >
          <img v-if="p.thumb" :src="p.thumb" :alt="$t('exam.pageN', { n: i + 1 })" draggable="false" />
          <span v-else class="pdf"><UIcon name="i-lucide-file-text" />PDF</span>
          <span class="pno num">{{ i + 1 }}</span>
          <span
            class="pgrip"
            :aria-label="$t('exam.dragHint')"
            @pointerdown.stop="startPageDrag($event, i, true)"
          >
            <UIcon name="i-lucide-grip-vertical" class="size-3.5" aria-hidden="true" />
          </span>
          <span class="pact" data-no-drag>
            <UButton color="neutral" variant="ghost" square size="xs" icon="i-lucide-chevron-left" :disabled="i === 0" :aria-label="$t('exam.moveUp')" @click="movePage(i, -1)" />
            <UButton color="neutral" variant="ghost" square size="xs" icon="i-lucide-x" :aria-label="$t('common.remove')" @click="removePage(i)" />
            <UButton color="neutral" variant="ghost" square size="xs" icon="i-lucide-chevron-right" :disabled="i === pages.length - 1" :aria-label="$t('exam.moveDown')" @click="movePage(i, 1)" />
          </span>
        </li>
      </ol>
      <div v-if="uploaded.length" class="my-2 space-y-1.5">
        <p class="small ok-line m-0"><Icon name="check" style="width: 14px; height: 14px" /> {{ $t('exam.scansUploaded', uploaded.length) }}</p>
        <ul class="flex flex-wrap gap-1.5 p-0 m-0 list-none" :aria-label="$t('lifecycle.uploadedScans')">
          <li v-for="file in uploaded" :key="file" class="inline-flex items-center gap-1 rounded-md border border-default bg-default px-2 py-0.5 text-xs font-mono">
            <span>{{ file }}</span>
            <UButton
              variant="ghost"
              color="neutral"
              size="xs"
              square
              icon="i-lucide-trash-2"
              :aria-label="$t('lifecycle.deleteScan')"
              :title="$t('lifecycle.deleteScan')"
              @click="removeUploadedScan(file)"
            />
          </li>
        </ul>
      </div>
      <div class="row">
        <UButton
          :color="pages.length ? 'primary' : 'neutral'"
          :variant="pages.length ? 'solid' : 'outline'"
          :disabled="!files.length || preparing > 0"
          :loading="uploading"
          @click="upload"
        >
          {{ pages.length ? $t('exam.uploadPages', pages.length) : $t('exam.upload') }}
        </UButton>
        <JobButton :job="gradeJob" :label="$t('exam.gradeNow')" :running-label="$t('exam.grading')" variant="primary" :disabled="files.length > 0" @start="grade" />
      </div>
    </section>

    <UAlert
      v-if="gradeErrors.length"
      color="error"
      icon="i-lucide-circle-alert"
      orientation="horizontal"
      class="my-3.5"
      :description="$t('exam.gradeErrors', { list: gradeErrors.map((i) => i.n).join(', ') }, gradeErrors.length)"
    >
      <template #actions>
        <JobButton :job="gradeJob" :label="$t('exam.regrade')" :running-label="$t('exam.grading')" variant="small" @start="grade" />
      </template>
    </UAlert>
    <UAlert
      v-if="confErr.length"
      color="error"
      icon="i-lucide-circle-alert"
      class="my-3.5"
      :description="$t('exam.confidentErrors', { n: confErr.length, list: confErr.map((i) => i.n).join(', ') }, confErr.length)"
    />
    <div class="row noprint relearn">
      <UButton v-if="weak.length" size="md" color="primary" variant="solid" icon="i-lucide-refresh-cw" :loading="relearning" @click="relearn">
        {{ $t('exam.relearn', weak.length) }}
      </UButton>
      <UButton
        v-if="backTo"
        :to="backTo"
        size="md"
        :color="weak.length ? 'neutral' : 'primary'"
        :variant="weak.length ? 'outline' : 'solid'"
        trailing-icon="i-lucide-check"
      >
        {{ $t('exam.finish') }}
      </UButton>
      <UButton
        v-else
        :to="{ name: 'learn', params: { id } }"
        size="md"
        :color="weak.length ? 'neutral' : 'primary'"
        :variant="weak.length ? 'outline' : 'solid'"
        trailing-icon="i-lucide-arrow-right"
      >
        {{ $t('exam.continue') }}
      </UButton>
    </div>

    <ItemReview v-for="it in a.items" :key="it.n" :it="it" :lang="a.lang" :course="id" :contestable="a.status !== 'in_progress'" @contest="contest" />

    <footer class="noprint finish-bar">
      <span class="finish-note">{{ a.status === 'graded' ? $t('exam.doneNote') : $t('exam.submittedNote') }}</span>
      <UButton
        v-if="backTo"
        :to="backTo"
        size="lg"
        color="primary"
        variant="solid"
        trailing-icon="i-lucide-check"
      >
        {{ $t('exam.finish') }}
      </UButton>
      <UButton
        v-else
        :to="{ name: 'learn', params: { id } }"
        size="lg"
        color="primary"
        variant="solid"
        trailing-icon="i-lucide-arrow-right"
      >
        {{ $t('exam.continue') }}
      </UButton>
    </footer>
  </div>
</template>

<style scoped>
.review { max-width: 780px; margin: 0 auto; }
.r-head { margin: 12px 0 24px; }
.score { font-size: clamp(2.6rem, 2rem + 3vw, 4rem); margin: 0 0 8px; font-weight: 620; font-variant-numeric: tabular-nums; letter-spacing: -0.03em; }
.score.pending { font-size: clamp(1.5rem, 1.2rem + 1.2vw, 2rem); font-weight: 600; }
.over { font-size: .42em; color: var(--muted); margin-left: 4px; font-weight: 400; }
.score-bar { width: min(300px, 100%); height: 7px; border-radius: 999px; background: var(--surface-3); overflow: hidden; margin: 0 0 12px; }
.score-bar-fill { display: block; height: 100%; border-radius: 999px; transition: width 420ms var(--ease); }
.score-bar-fill.ok { background: var(--ok); }
.score-bar-fill.warn { background: var(--warn); }
.score-bar-fill.bad { background: var(--bad); }
.gstate { margin: 0 0 6px; }
.relearn { margin: 14px 0 8px; }
.scans { padding: 18px 22px; margin: 14px 0; }
.scans h2 { margin: 0 0 4px; font-size: 1.2rem; }
.drop {
  display: flex; flex-direction: column; align-items: center; gap: 8px; padding: 26px;
  border: 1.5px dashed var(--rule-strong); border-radius: var(--radius); cursor: pointer; color: var(--muted); margin: 10px 0;
}
.drop.over, .drop:hover { border-color: var(--primary); color: var(--primary); background: var(--primary-soft); }
.drop:has(input:focus-visible) { outline: 2px solid var(--primary); outline-offset: 2px; }
.drop .ico { width: 26px; height: 26px; }
.pick-row { display: flex; gap: 10px; margin: 12px 0; flex-wrap: wrap; }
.pick {
  flex: 1; min-width: 140px; min-height: 48px; display: flex; align-items: center; justify-content: center; gap: 8px;
  border: 1px solid var(--rule-strong); border-radius: var(--radius); background: var(--surface); font-weight: 500; cursor: pointer;
}
.pick.primary { background: var(--primary); border-color: var(--primary); color: var(--primary-ink); }
.pick:has(input:focus-visible), .pick:focus-visible { outline: 2px solid var(--primary); outline-offset: 2px; }
/* Touch screens keep the native camera input as the only camera fallback. */
@media (pointer: coarse) { .drop { display: none; } }
.pages { list-style: none; padding: 0; margin: 4px 0 12px; display: grid; grid-template-columns: repeat(auto-fill, minmax(min(100%, 104px), 1fr)); gap: 10px; }
/* Standalone card class styles so body-mounted drag ghosts match 1:1. */
.page-card { position: relative; border: 1px solid var(--rule); border-radius: var(--radius); overflow: hidden; background: var(--surface); cursor: grab; transition: border-color var(--t-fast) var(--ease); }
.page-card:hover { border-color: var(--primary-line); }
.page-card:focus-visible { outline: 2px solid var(--primary); outline-offset: 2px; }
.page-card:active { cursor: grabbing; }
.page-card img { display: block; width: 100%; aspect-ratio: 3 / 4; object-fit: cover; user-select: none; -webkit-user-drag: none; }
.page-card .pdf { display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 4px; aspect-ratio: 3 / 4; color: var(--muted); font: 600 12px var(--sans); }
.pno { position: absolute; top: 6px; left: 6px; min-width: 22px; padding: 0 6px; border-radius: 999px; background: var(--ink); color: var(--bg); box-shadow: 0 0 0 1px var(--bg); font: 600 12px/22px var(--sans); text-align: center; }
.pgrip { position: absolute; top: 6px; right: 6px; display: inline-grid; place-items: center; width: 22px; height: 22px; border-radius: 6px; background: var(--surface); color: var(--ink); border: 1px solid var(--rule-strong); box-shadow: var(--shadow-xs); cursor: grab; touch-action: none; }
.pact { display: flex; justify-content: space-between; border-top: 1px solid var(--rule); }
.ok-line { display: flex; align-items: center; gap: 6px; color: var(--ok); }
.finish-bar {
  margin-top: 28px;
  padding-top: 18px;
  border-top: 1px solid var(--rule);
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  flex-wrap: wrap;
}
.finish-note { font: 500 var(--fs-sm)/1.4 var(--sans); color: var(--muted); }
@media (max-width: 480px) {
  .scans { padding: 14px; }
  .relearn > :first-child { flex: 1 1 100%; justify-content: center; }
  .finish-bar > :last-child { width: 100%; justify-content: center; }
}
</style>
