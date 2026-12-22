<script setup lang="ts">
// Docked, drag-resizable agentic side panel (inspired by Cursor, Zed, Claude Code, Antigravity).
// Lazy-loaded (0 kB added to entryJsGzip). Markdown & icons are DOMPurify-sanitized.
import { computed, nextTick, onBeforeUnmount, reactive, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRoute, useRouter } from 'vue-router'
import type { MaterialRole, ProviderId } from '~/api/types'
import { api } from '~/api/client'
import { useAppStore } from '~/stores/app'
import { useChatStore, type ChatAttachmentMeta, type ChatInlineSegment, type ChatMessage } from '~/stores/chat'
import { openDrawer, useJobsStore } from '~/stores/jobs'
import { useLibraryStore } from '~/stores/library'
import { useUiStore } from '~/stores/ui'
import { useResizable } from '~/composables/useResizable'
import { describeProposal, humanToolAction, isInActiveExam, type ActionContext } from '~/lib/actions'
import { buildProactiveChips } from '~/lib/proactiveContext'
import { fmtClock, fmtCompact } from '~/lib/format'
import { useNow } from '~/lib/now'
import { reportError, toast } from '~/stores/toasts'
import { hasCourseDrag, readCourseDrag } from '~/lib/drag'
import CarrelMarkdown from './CarrelMarkdown.vue'
import ProviderIcon from './ProviderIcon.vue'
import ModelPicker from './assistant/ModelPicker.vue'
import ComposerMenu, { type ComposerMenuItem } from './assistant/ComposerMenu.vue'
import InlineComposer, { type InlineTrigger } from './assistant/InlineComposer.vue'

const { t } = useI18n()
const route = useRoute()
const router = useRouter()
const appStore = useAppStore()
const libStore = useLibraryStore()
const jobsStore = useJobsStore()
const uiStore = useUiStore()
const chatStore = useChatStore()
const now = useNow(1000)

const panelResize = useResizable({
  storageKey: 'carrel.assistant.width',
  defaultSize: 420,
  min: 320,
  max: () => (typeof window !== 'undefined' ? Math.min(920, Math.round(window.innerWidth * 0.62)) : 760),
  axis: 'horizontal',
  direction: -1,
})

const draft = ref('')
const draftEmpty = ref(true)
const inlineTrigger = ref<InlineTrigger | null>(null)
const listEl = ref<HTMLElement | null>(null)
const composerRef = ref<InstanceType<typeof InlineComposer> | null>(null)
const fileInputEl = ref<HTMLInputElement | null>(null)
const modelPickerRef = ref<{ openPicker: () => void } | null>(null)

interface PendingAttachment {
  id: string
  file: File
  name: string
  size: number
  type: string
  previewUrl?: string
}

const pendingFiles = ref<PendingAttachment[]>([])
const draggingFiles = ref(false)
const draggingCourse = ref(false)
let dragDepth = 0
const savingMsgId = ref<string | null>(null)
const saveRole = ref<MaterialRole>('course')
const runtimeFiles = new Map<string, File>()
const previewUrls = new Map<string, string>()
let attachSeq = 0

function fmtBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`
}

function fmtMsgTime(iso: string): string {
  try {
    return new Date(iso).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })
  } catch {
    return ''
  }
}

function addFiles(list: FileList | File[], insertInline = true) {
  const arr = Array.from(list)
  for (const file of arr) {
    const id = `att_${Date.now()}_${++attachSeq}`
    const isImg = file.type.startsWith('image/')
    const previewUrl = isImg ? URL.createObjectURL(file) : undefined
    if (previewUrl) previewUrls.set(id, previewUrl)
    runtimeFiles.set(id, file)
    const name = file.name || `image-${attachSeq}.png`
    pendingFiles.value.push({
      id,
      file,
      name,
      size: file.size,
      type: file.type || 'application/octet-stream',
      previewUrl,
    })
    if (insertInline) {
      composerRef.value?.insertFile(id, name)
    }
  }
}

function removePending(id: string, removeChip = true) {
  const url = previewUrls.get(id)
  if (url) {
    URL.revokeObjectURL(url)
    previewUrls.delete(id)
  }
  runtimeFiles.delete(id)
  pendingFiles.value = pendingFiles.value.filter((a) => a.id !== id)
  if (removeChip) composerRef.value?.removeFileChip(id)
}

function onFilePick(ev: Event) {
  const input = ev.target as HTMLInputElement
  if (input.files?.length) addFiles(input.files, true)
  input.value = ''
}

function onPasteFiles(files: File[]) {
  if (files.length) addFiles(files, true)
}

function onPaneDragEnter(ev: DragEvent) {
  dragDepth++
  if (hasCourseDrag(ev.dataTransfer)) {
    draggingCourse.value = true
    draggingFiles.value = false
  } else if (ev.dataTransfer?.types?.includes('Files')) {
    draggingFiles.value = true
    draggingCourse.value = false
  }
}

function onPaneDragOver(ev: DragEvent) {
  if (hasCourseDrag(ev.dataTransfer)) {
    draggingCourse.value = true
    draggingFiles.value = false
  } else if (ev.dataTransfer?.types?.includes('Files')) {
    draggingFiles.value = true
    draggingCourse.value = false
  }
}

function onPaneDragLeave() {
  dragDepth = Math.max(0, dragDepth - 1)
  if (dragDepth === 0) {
    draggingFiles.value = false
    draggingCourse.value = false
  }
}

function onDropPane(ev: DragEvent) {
  dragDepth = 0
  draggingFiles.value = false
  draggingCourse.value = false
  const course = readCourseDrag(ev.dataTransfer)
  if (course) {
    composerRef.value?.insertCourseAtPoint(ev.clientX, ev.clientY, course.id, course.label, course.color)
    return
  }
  if (ev.dataTransfer?.files?.length) {
    addFiles(ev.dataTransfer.files, true)
  }
}

function onComposerChange(snap: { text: string; isEmpty: boolean }) {
  draft.value = snap.text
  draftEmpty.value = snap.isEmpty
}

function onComposerTrigger(state: InlineTrigger | null) {
  inlineTrigger.value = state
}

function courseColor(id: string): string | undefined {
  return libStore.cards.find((x) => x.id === id)?.color
}

function isTextLike(file: File): boolean {
  if (file.type.startsWith('text/')) return true
  return /\.(md|txt|json|yaml|yml|toml|py|rs|ts|tsx|js|jsx|vue|css|html|sql|sh|c|h|cpp|java|go|tex|csv)$/i.test(file.name)
}

async function buildAttachmentWireText(atts: PendingAttachment[]): Promise<string> {
  if (!atts.length) return ''
  const lines: string[] = []
  let textBudget = 12_000
  for (const att of atts) {
    lines.push(`[Attached file: ${att.name} (${att.type}, ${fmtBytes(att.size)})]`)
    if (isTextLike(att.file) && att.size <= 16_000 && textBudget > 0) {
      try {
        const raw = await att.file.text()
        const clipped = raw.slice(0, Math.min(4_000, textBudget))
        textBudget -= clipped.length
        lines.push(`\`\`\`\n${clipped}${raw.length > clipped.length ? '\n…' : ''}\n\`\`\``)
      } catch {
        /* ignore unreadable */
      }
    }
  }
  return lines.join('\n')
}

async function saveFilesToCourse(files: File[], courseId: string, msgId?: string) {
  if (!files.length || !courseId) return
  savingMsgId.value = msgId ?? 'pending'
  try {
    const res = await api.uploadCourseFiles(courseId, files, { role: saveRole.value })
    const paths = res.files.map((f) => f.path)
    if (msgId) {
      chatStore.markAttachmentsSaved(msgId, courseId, paths)
    } else {
      for (const att of [...pendingFiles.value]) removePending(att.id, true)
    }
    await libStore.loadCourses()
    toast({
      kind: 'ok',
      title: t('assistant.uploadOk', { n: paths.length, course: courseLabel(courseId) }, paths.length),
    })
  } catch (e) {
    reportError(e)
  } finally {
    savingMsgId.value = null
  }
}

function filesForMessage(msg: ChatMessage): File[] {
  return (msg.attachments ?? [])
    .map((a) => runtimeFiles.get(a.id))
    .filter((f): f is File => Boolean(f))
}

function previewForId(id: string): string | undefined {
  return previewUrls.get(id)
}

onBeforeUnmount(() => {
  for (const url of previewUrls.values()) URL.revokeObjectURL(url)
  previewUrls.clear()
})

const threadsOpen = ref(false)
const menuIndex = ref(0)
const menuForce = ref<'slash' | 'mention' | null>(null)
const thinkingOverrides = reactive<Record<string, boolean>>({})
const toolOverrides = reactive<Record<string, boolean>>({})
const stepOverrides = reactive<Record<string, boolean>>({})
const copiedMsgId = ref<string | null>(null)

const activeCourseId = computed(() => (typeof route.params.id === 'string' ? route.params.id : null))
const activeLessonId = computed(() => (typeof route.params.lid === 'string' ? route.params.lid : null))
const dismissedCtxKey = ref('')
const extraCourses = ref<string[]>([])
const ctxKey = computed(() => `${activeCourseId.value ?? ''}/${activeLessonId.value ?? ''}`)
watch(ctxKey, () => {
  dismissedCtxKey.value = ''
})

const courseLabel = (id: string) => {
  const c = libStore.cards.find((x) => x.id === id)
  return c?.short || c?.title || id
}
const contextAttached = computed(() => !!activeCourseId.value && dismissedCtxKey.value !== ctxKey.value)
const attachedExtra = computed(() => extraCourses.value.filter((id) => id !== activeCourseId.value))

const actionCtx = computed<ActionContext>(() => ({
  router,
  routeName: route.name,
  activeCourseId: contextAttached.value ? activeCourseId.value : attachedExtra.value[0] ?? null,
  activeExamInProgress: uiStore.activeExamInProgress,
}))

const examGuardOn = computed(() => isInActiveExam(actionCtx.value))
const activeJobCount = computed(() => jobsStore.activeJobs.length)
const target = computed(() => chatStore.effectiveTarget)

const chips = computed(() =>
  buildProactiveChips({
    courses: libStore.cards,
    jobs: jobsStore.jobList,
    activeCourseId: activeCourseId.value,
    lang: appStore.info?.settings.ui_lang ?? 'en',
  }),
)

const open = computed({
  get: () => uiStore.assistantOpen,
  set: (v: boolean) => {
    uiStore.assistantOpen = v
  },
})

const liveElapsed = computed(() => {
  void now.value
  if (!chatStore.streamStartedAt) return ''
  return fmtClock(Math.max(0, Date.now() - chatStore.streamStartedAt))
})

const slashCommands = computed<ComposerMenuItem[]>(() => [
  { id: 'review', label: '/review', hint: t('assistant.cmdReview'), icon: 'i-lucide-zap' },
  { id: 'exam', label: '/exam', hint: t('assistant.cmdExam'), icon: 'i-lucide-file-check-2' },
  { id: 'search', label: '/search', hint: t('assistant.cmdSearch'), icon: 'i-lucide-search' },
  { id: 'plan', label: '/plan', hint: t('assistant.cmdPlan'), icon: 'i-lucide-list-tree' },
  { id: 'usage', label: '/usage', hint: t('assistant.cmdUsage'), icon: 'i-lucide-activity' },
  { id: 'theme', label: '/theme', hint: t('assistant.cmdTheme'), icon: 'i-lucide-sun-moon' },
  { id: 'model', label: '/model', hint: t('assistant.cmdModel'), icon: 'i-lucide-cpu' },
  { id: 'settings', label: '/settings', hint: t('assistant.cmdSettings'), icon: 'i-lucide-settings' },
  { id: 'clear', label: '/clear', hint: t('assistant.cmdClear'), icon: 'i-lucide-plus' },
])

const menuState = computed<{ mode: 'slash' | 'mention'; items: ComposerMenuItem[]; fromTrigger: boolean } | null>(() => {
  const courseItems = (q: string) =>
    libStore.cards
      .filter((c) => !c.restricted)
      .filter(
        (c) =>
          !q ||
          c.id.toLowerCase().includes(q) ||
          c.short.toLowerCase().includes(q) ||
          c.title.toLowerCase().includes(q),
      )
      .slice(0, 8)
      .map((c) => ({
        id: c.id,
        label: c.short || c.title,
        hint: c.title !== c.short ? c.title : undefined,
        icon: 'i-lucide-book-open',
        badge: c.stats?.due ? `${c.stats.due}` : undefined,
      }))

  if (menuForce.value === 'mention') {
    const items = courseItems('')
    return items.length ? { mode: 'mention', items, fromTrigger: false } : null
  }
  if (menuForce.value === 'slash') {
    return { mode: 'slash', items: slashCommands.value, fromTrigger: false }
  }
  const trig = inlineTrigger.value
  if (trig?.mode === 'slash') {
    const q = trig.query.toLowerCase()
    const items = slashCommands.value.filter(
      (it) => it.id.includes(q) || (it.hint ?? '').toLowerCase().includes(q),
    )
    return items.length ? { mode: 'slash', items, fromTrigger: true } : null
  }
  if (trig?.mode === 'mention') {
    const items = courseItems(trig.query.toLowerCase())
    return items.length ? { mode: 'mention', items, fromTrigger: true } : null
  }
  return null
})

watch(
  () => menuState.value?.items.length ?? 0,
  () => {
    menuIndex.value = 0
  },
)

async function pickMenuItem(item: ComposerMenuItem) {
  const state = menuState.value
  if (!state) return
  menuForce.value = null
  if (state.mode === 'mention') {
    composerRef.value?.insertCourse(item.id, item.label, courseColor(item.id), state.fromTrigger)
    inlineTrigger.value = null
    return
  }

  composerRef.value?.clear()
  inlineTrigger.value = null
  if (item.id === 'clear') {
    chatStore.newThread()
  } else if (item.id === 'settings') {
    open.value = false
    void router.push({ name: 'settings' })
  } else if (item.id === 'model') {
    await nextTick()
    modelPickerRef.value?.openPicker()
  } else if (item.id === 'theme') {
    const cur = appStore.info?.settings.theme ?? 'system'
    try {
      await appStore.saveSettings({ theme: cur === 'dark' ? 'light' : 'dark' })
    } catch (e) {
      reportError(e)
    }
  } else if (item.id === 'review') {
    const cid =
      actionCtx.value.activeCourseId ||
      [...libStore.cards].sort((a, b) => (b.stats?.due ?? 0) - (a.stats?.due ?? 0))[0]?.id
    if (cid) {
      try {
        const attempt = await api.createAttempt(cid, { kind: 'sprint', count: 5, minutes: 5, mode: 'screen' })
        await router.push({ name: 'attempt', params: { id: cid, aid: attempt.id } })
      } catch (e) {
        reportError(e)
      }
    }
  } else if (item.id === 'exam') {
    if (actionCtx.value.activeCourseId) {
      void router.push({ name: 'practice', params: { id: actionCtx.value.activeCourseId } })
    } else {
      await submit('Help me start an exam on my most due course.')
    }
  } else if (item.id === 'search') {
    composerRef.value?.setText('Search the active course for ')
    await nextTick()
    composerRef.value?.focus()
  } else if (item.id === 'plan') {
    await submit('Inspect my active course syllabus and propose next lessons or planning tasks.')
  } else if (item.id === 'usage') {
    await submit('Check my token usage and any running or recent background tasks.')
  }
}

watch(
  () => [uiStore.assistantOpen, uiStore.assistantPrefill] as const,
  async ([isOpen, prefill]) => {
    if (!isOpen) {
      menuForce.value = null
      inlineTrigger.value = null
      threadsOpen.value = false
      return
    }
    await nextTick()
    if (prefill) {
      composerRef.value?.setText(prefill)
      uiStore.assistantPrefill = ''
    }
    composerRef.value?.focus()
    scrollToBottom()
  },
  { immediate: true },
)

watch(
  () =>
    chatStore.visibleMessages
      .map((m) => `${m.id}:${m.content.length}:${m.thinking?.length ?? 0}:${m.activities?.length ?? 0}`)
      .join('|'),
  () => scrollToBottom(),
)

function scrollToBottom() {
  void nextTick(() => {
    if (listEl.value) listEl.value.scrollTop = listEl.value.scrollHeight
  })
}

async function submit(text?: string) {
  const snap = text ? null : composerRef.value?.getSnapshot()
  const prompt = (text ?? snap?.text ?? draft.value).trim()
  const atts = text ? [] : [...pendingFiles.value]
  if ((!prompt && !atts.length) || chatStore.streaming) return
  menuForce.value = null
  inlineTrigger.value = null
  const wireAppend = await buildAttachmentWireText(atts)
  const meta: ChatAttachmentMeta[] = atts.map((a) => ({
    id: a.id,
    name: a.name,
    size: a.size,
    type: a.type,
  }))
  const mentionedCourses = snap?.courseIds ?? []
  const mergedExtras = [...new Set([...attachedExtra.value, ...mentionedCourses])]
  const segs: ChatInlineSegment[] | undefined = snap?.segments
  if (!text) {
    composerRef.value?.clear()
    draft.value = ''
    draftEmpty.value = true
    pendingFiles.value = []
  }
  await chatStore.sendMessage(prompt, actionCtx.value, mergedExtras, meta, wireAppend, segs)
}

function onKeydown(ev: KeyboardEvent) {
  if (ev.defaultPrevented || ev.isComposing) return
  const state = menuState.value
  if (state) {
    if (ev.key === 'ArrowDown') {
      ev.preventDefault()
      menuIndex.value = (menuIndex.value + 1) % state.items.length
      return
    }
    if (ev.key === 'ArrowUp') {
      ev.preventDefault()
      menuIndex.value = (menuIndex.value - 1 + state.items.length) % state.items.length
      return
    }
    if (ev.key === 'Enter' || ev.key === 'Tab') {
      ev.preventDefault()
      const chosen = state.items[menuIndex.value]
      if (chosen) void pickMenuItem(chosen)
      return
    }
    if (ev.key === 'Escape') {
      ev.preventDefault()
      menuForce.value = null
      return
    }
  }
  if (ev.key === 'Escape') {
    ev.preventDefault()
    open.value = false
    return
  }
  if (ev.key === 'Enter' && !ev.shiftKey) {
    ev.preventDefault()
    void submit()
  }
}

function isThinkingOpen(msg: ChatMessage, idx: number): boolean {
  if (thinkingOverrides[msg.id] !== undefined) return thinkingOverrides[msg.id]!
  return chatStore.streaming && idx === chatStore.visibleMessages.length - 1 && !msg.content
}

function thinkingLabel(msg: ChatMessage, idx: number): string {
  const isLive = chatStore.streaming && idx === chatStore.visibleMessages.length - 1 && !msg.content
  if (isLive) return t('assistant.thinking')
  if (msg.thinkingMs && msg.thinkingMs > 0) return t('assistant.thoughtFor', { s: (msg.thinkingMs / 1000).toFixed(1) })
  return t('assistant.reasoning')
}

async function copyMessage(msg: ChatMessage) {
  try {
    await navigator.clipboard.writeText(msg.content)
    copiedMsgId.value = msg.id
    window.setTimeout(() => {
      if (copiedMsgId.value === msg.id) copiedMsgId.value = null
    }, 1500)
  } catch (e) {
    reportError(e)
  }
}

async function handleUndo(logId: string) {
  try {
    await chatStore.runUndo(logId)
  } catch (e) {
    reportError(e)
  }
}

const shortModel = (model?: string) => (!model ? '' : model.includes('/') ? model.split('/').pop()! : model)
function parseArgsSafe(raw?: string): Record<string, unknown> {
  if (!raw) return {}
  try {
    const parsed: unknown = JSON.parse(raw)
    return parsed && typeof parsed === 'object' && !Array.isArray(parsed)
      ? (parsed as Record<string, unknown>)
      : {}
  } catch {
    return {}
  }
}
function toolHumanLabel(log: { name: string; argsPreview?: string }): string {
  return humanToolAction(log.name, parseArgsSafe(log.argsPreview))
}
function formatArgs(args: Record<string, unknown>): string {
  try {
    return JSON.stringify(args, null, 2)
  } catch {
    return ''
  }
}
const uiLang = computed(() => appStore.info?.settings.ui_lang ?? 'en')
const proposalView = (steps: { name: string; arguments: Record<string, unknown>; meta: { name: any; tier: any; title: string; detail?: string; danger: boolean; providerMeta?: string } }[]) =>
  describeProposal(steps, uiLang.value)
const canDeleteCurrentThread = computed(
  () => chatStore.threads.length > 1 || chatStore.activeThread.messages.length > 0,
)
</script>

<template>
  <Transition name="crl-asst-fade" appear>
    <div v-if="open" class="asst-backdrop noprint" aria-hidden="true" @click="open = false" />
  </Transition>
  <Transition name="crl-asst-pane" appear>
    <div
      v-if="open"
      class="asst-dock noprint"
      :class="{ 'is-resizing': panelResize.dragging.value }"
      :style="{ '--asst-w': `${panelResize.size.value}px` }"
    >
      <aside
        class="asst-pane"
        :class="{ 'is-dragover': draggingFiles || draggingCourse }"
        role="complementary"
        :aria-label="t('assistant.title')"
        @dragenter="onPaneDragEnter"
        @dragover.prevent="onPaneDragOver"
        @dragleave="onPaneDragLeave"
        @drop.prevent="onDropPane"
      >
    <div v-if="draggingCourse" class="asst-drop-veil" aria-hidden="true">
      <UIcon name="i-lucide-at-sign" class="size-6" />
      <span>{{ t('assistant.dropCourse') }}</span>
    </div>
    <div v-else-if="draggingFiles" class="asst-drop-veil" aria-hidden="true">
      <UIcon name="i-lucide-upload" class="size-6" />
      <span>{{ t('assistant.dropFiles') }}</span>
    </div>
    <div
      class="asst-resize"
      :class="{ 'is-dragging': panelResize.dragging.value }"
      role="separator"
      aria-orientation="vertical"
      :aria-valuenow="panelResize.size.value"
      :aria-valuemin="320"
      tabindex="0"
      :aria-label="t('assistant.resizePanel')"
      @pointerdown="panelResize.onPointerDown"
      @dblclick="panelResize.reset"
      @keydown="panelResize.onKeydown"
    />

    <header class="asst-head">
      <UPopover v-model:open="threadsOpen" :content="{ side: 'bottom', align: 'start', sideOffset: 4 }">
        <button type="button" class="asst-thread-btn" :title="t('assistant.threads')">
          <span class="asst-title truncate">{{ chatStore.activeThread.title || t('assistant.title') }}</span>
          <UIcon name="i-lucide-chevron-down" class="size-3.5 shrink-0 text-muted" aria-hidden="true" />
        </button>
        <template #content>
          <div class="asst-thr-pop">
            <button type="button" class="asst-thr-new" @click="chatStore.newThread(); threadsOpen = false">
              <UIcon name="i-lucide-plus" class="size-3.5 shrink-0" aria-hidden="true" />
              <span>{{ t('assistant.newThread') }}</span>
            </button>
            <div class="asst-thr-list">
              <div
                v-for="thr in chatStore.threads"
                :key="thr.id"
                class="asst-thr-row"
                :class="{ 'is-active': thr.id === chatStore.activeThreadId }"
              >
                <button
                  type="button"
                  class="asst-thr-item"
                  @click="chatStore.switchThread(thr.id); threadsOpen = false"
                >
                  <span class="truncate">{{ thr.title || t('assistant.untitledThread') }}</span>
                </button>
                <button
                  v-if="chatStore.threads.length > 1 || thr.messages.length > 0"
                  type="button"
                  class="asst-thr-del"
                  :title="t('assistant.deleteThread')"
                  :aria-label="t('assistant.deleteThread')"
                  @click.stop="chatStore.deleteThread(thr.id)"
                >
                  <UIcon name="i-lucide-trash-2" class="size-3" aria-hidden="true" />
                </button>
              </div>
            </div>
          </div>
        </template>
      </UPopover>

      <div class="asst-head-actions">
        <button v-if="activeJobCount > 0" type="button" class="asst-jobs-dot" :title="t('assistant.activeJobs', { n: activeJobCount }, activeJobCount)" @click="openDrawer()">
          <UIcon name="i-lucide-loader-circle" class="size-3 animate-spin motion-reduce:animate-none" aria-hidden="true" />
          <span class="tabular-nums">{{ activeJobCount }}</span>
        </button>
        <UButton v-if="canDeleteCurrentThread" variant="ghost" color="neutral" size="xs" square icon="i-lucide-trash-2" :title="t('assistant.deleteThread')" :aria-label="t('assistant.deleteThread')" @click="chatStore.deleteThread(chatStore.activeThreadId)" />
        <UButton variant="ghost" color="neutral" size="xs" square icon="i-lucide-square-pen" :title="t('assistant.newThread')" :aria-label="t('assistant.newThread')" @click="chatStore.newThread()" />
        <UButton variant="ghost" color="neutral" size="xs" square icon="i-lucide-x" :aria-label="t('common.close')" @click="open = false" />
      </div>
    </header>

    <div v-if="examGuardOn" class="asst-guard" role="status">
      <UIcon name="i-lucide-shield-alert" class="size-3.5 shrink-0" aria-hidden="true" />
      <span>{{ t('assistant.examGuard') }}</span>
    </div>

    <div ref="listEl" class="asst-body">
      <section v-if="!chatStore.visibleMessages.length" class="asst-empty">
        <span class="asst-mark" aria-hidden="true">
          <UIcon name="i-lucide-sparkles" class="size-5" />
        </span>
        <p class="asst-empty-lead">{{ t('assistant.welcome') }}</p>
        <ul v-if="chips.length" class="asst-chips">
          <li v-for="chip in chips" :key="chip.id">
            <button type="button" class="asst-chip" @click="submit(chip.prompt)">
              <UIcon :name="chip.icon" class="size-3.5 shrink-0 text-muted" aria-hidden="true" />
              <span class="flex-1">{{ chip.label }}</span>
              <UIcon name="i-lucide-arrow-right" class="size-3.5 shrink-0 asst-chip-arr" aria-hidden="true" />
            </button>
          </li>
        </ul>
      </section>

      <template v-else>
        <article
          v-for="(msg, idx) in chatStore.visibleMessages"
          :key="msg.id"
          class="asst-turn"
          :class="`is-${msg.role}`"
        >
          <div v-if="msg.role === 'user'" class="asst-wa-wrap">
            <div class="asst-wa-bubble">
              <div v-if="msg.attachments?.length" class="asst-msg-atts">
                <template v-for="att in msg.attachments" :key="att.id">
                  <img
                    v-if="previewForId(att.id)"
                    :src="previewForId(att.id)"
                    :alt="att.name"
                    class="asst-att-thumb"
                  />
                  <div v-else class="asst-att-chip is-in-bubble">
                    <UIcon name="i-lucide-file-text" class="size-3.5 shrink-0" aria-hidden="true" />
                    <span class="truncate">{{ att.name }}</span>
                    <span class="asst-att-size">{{ fmtBytes(att.size) }}</span>
                  </div>
                </template>
              </div>
              <div v-if="msg.inlineSegments?.length" class="asst-wa-text">
                <template v-for="(seg, si) in msg.inlineSegments" :key="si">
                  <span v-if="seg.kind === 'text'">{{ seg.text }}</span>
                  <span
                    v-else-if="seg.kind === 'course'"
                    class="asst-inline-chip is-course"
                    :style="courseColor(seg.id) ? { '--chip-accent': courseColor(seg.id) } : undefined"
                  >@{{ seg.label }}</span>
                  <span v-else class="asst-inline-chip is-file">📎 {{ seg.label }}</span>
                </template>
              </div>
              <div v-else-if="msg.content" class="asst-wa-text">{{ msg.content }}</div>
              <div class="asst-wa-foot">
                <span class="asst-wa-time tabular-nums">{{ fmtMsgTime(msg.at) }}</span>
              </div>
            </div>
            <div v-if="msg.attachments?.length" class="asst-att-save-row">
              <template v-if="msg.attachments[0]?.savedCourse">
                <span class="asst-saved-tag">
                  <UIcon name="i-lucide-check" class="size-3" aria-hidden="true" />
                  {{ t('assistant.savedTo', { course: courseLabel(msg.attachments[0].savedCourse) }) }}
                </span>
              </template>
              <button
                v-else-if="actionCtx.activeCourseId && filesForMessage(msg).length"
                type="button"
                class="asst-save-btn"
                :disabled="savingMsgId === msg.id"
                @click="saveFilesToCourse(filesForMessage(msg), actionCtx.activeCourseId!, msg.id)"
              >
                <UIcon name="i-lucide-folder-plus" class="size-3" aria-hidden="true" />
                <span>{{ t('assistant.saveToCourse') }} → @{{ courseLabel(actionCtx.activeCourseId) }}</span>
              </button>
            </div>
          </div>

          <template v-else-if="msg.role === 'assistant'">
            <!-- Quiet inline thinking disclosure -->
            <div v-if="msg.thinking" class="asst-think">
              <button type="button" class="asst-think-head" @click="thinkingOverrides[msg.id] = !isThinkingOpen(msg, idx)">
                <UIcon :name="isThinkingOpen(msg, idx) ? 'i-lucide-chevron-down' : 'i-lucide-chevron-right'" class="size-3 shrink-0" aria-hidden="true" />
                <span>{{ thinkingLabel(msg, idx) }}</span>
              </button>
              <pre v-if="isThinkingOpen(msg, idx)" class="asst-think-body">{{ msg.thinking }}</pre>
            </div>

            <!-- Inline activity steps -->
            <ul v-if="msg.activities?.length" class="asst-acts">
              <li v-for="act in msg.activities" :key="act.id" class="asst-act-line">
                <UIcon :name="act.kind === 'failover' ? 'i-lucide-arrow-left-right' : 'i-lucide-dot'" class="size-3.5 shrink-0" aria-hidden="true" />
                <span class="truncate">{{ act.text }}</span>
              </li>
            </ul>

            <!-- Plain-language action rows; technical JSON hidden behind toggle -->
            <div v-if="msg.toolLogs?.length" class="asst-tools">
              <div v-for="log in msg.toolLogs" :key="log.id" class="asst-tool" :class="{ 'is-err': !log.ok }">
                <div class="asst-tool-row">
                  <UIcon :name="log.ok ? 'i-lucide-check' : 'i-lucide-x'" class="size-3 shrink-0" aria-hidden="true" />
                  <span class="asst-tool-name truncate">{{ toolHumanLabel(log) }}</span>
                  <span v-if="!log.ok && log.error" class="asst-tool-sum truncate">{{ log.error }}</span>
                  <button v-if="log.canUndo && !log.undone && chatStore.canUndo(log.id)" type="button" class="asst-link-btn" @click="handleUndo(log.id)">{{ t('assistant.undo') }}</button>
                  <span v-else-if="log.undone" class="asst-muted-it">{{ t('assistant.undone') }}</span>
                  <button v-if="log.argsPreview || log.outputPreview || log.summary" type="button" class="asst-link-btn muted" @click="toolOverrides[log.id] = !toolOverrides[log.id]">
                    {{ toolOverrides[log.id] ? t('assistant.hideTechDetails') : t('assistant.techDetails') }}
                  </button>
                </div>
                <div v-if="toolOverrides[log.id]" class="asst-tool-det">
                  <div class="asst-det-meta mono">{{ log.name }}<template v-if="log.summary"> · {{ log.summary }}</template></div>
                  <pre v-if="log.argsPreview" class="asst-det-pre">{{ log.argsPreview }}</pre>
                  <pre v-if="log.outputPreview" class="asst-det-pre">{{ log.outputPreview }}</pre>
                </div>
              </div>
            </div>

            <!-- Borderless editorial markdown response directly on canvas -->
            <div v-if="msg.content" class="asst-md">
              <CarrelMarkdown :source="msg.content" :course="actionCtx.activeCourseId || ''" compact />
            </div>

            <!-- Conversational yes/no approval -->
            <section
              v-if="msg.proposal"
              class="asst-prop"
              :class="{ 'is-danger': proposalView(msg.proposal.steps).danger, 'is-resolved': msg.proposal.status !== 'pending' }"
            >
              <header class="asst-prop-head">
                <span>{{ proposalView(msg.proposal.steps).prompt }}</span>
                <span v-if="msg.proposal.status !== 'pending'" class="asst-prop-state">
                  {{ msg.proposal.status === 'approved' ? proposalView(msg.proposal.steps).doneLabel : proposalView(msg.proposal.steps).skippedLabel }}
                </span>
              </header>
              <ul v-if="msg.proposal.steps.length > 1" class="asst-prop-steps">
                <li v-for="step in msg.proposal.steps" :key="step.id">
                  <label class="asst-step-label">
                    <input v-model="step.selected" type="checkbox" :disabled="msg.proposal.status !== 'pending'" />
                    <span class="min-w-0 flex-1">
                      <span class="asst-step-name" :class="{ 'is-danger': step.meta.danger }">{{ step.meta.title }}</span>
                      <span v-if="step.meta.detail" class="asst-step-detail">{{ step.meta.detail }}</span>
                    </span>
                  </label>
                </li>
              </ul>
              <p v-else-if="msg.proposal.steps[0]?.meta.detail" class="asst-step-detail m-0">
                {{ msg.proposal.steps[0].meta.detail }}
              </p>
              <div v-if="msg.proposal.status === 'pending'" class="asst-prop-actions">
                <UButton size="xs" :color="proposalView(msg.proposal.steps).danger ? 'error' : 'primary'" variant="solid" :disabled="!msg.proposal.steps.some((s) => s.selected) || chatStore.streaming" @click="chatStore.approveProposal(msg.proposal.id, actionCtx)">
                  {{ proposalView(msg.proposal.steps).yesLabel }}
                </UButton>
                <UButton size="xs" variant="outline" color="neutral" @click="chatStore.cancelProposal(msg.proposal.id)">
                  {{ proposalView(msg.proposal.steps).noLabel }}
                </UButton>
                <button
                  type="button"
                  class="asst-link-btn muted ml-auto"
                  @click="stepOverrides[msg.proposal.id] = !stepOverrides[msg.proposal.id]"
                >
                  {{ stepOverrides[msg.proposal.id] ? t('assistant.hideTechDetails') : t('assistant.techDetails') }}
                </button>
              </div>
              <div v-else class="asst-prop-actions">
                <button
                  type="button"
                  class="asst-link-btn muted"
                  @click="stepOverrides[msg.proposal.id] = !stepOverrides[msg.proposal.id]"
                >
                  {{ stepOverrides[msg.proposal.id] ? t('assistant.hideTechDetails') : t('assistant.techDetails') }}
                </button>
              </div>
              <div v-if="stepOverrides[msg.proposal.id]" class="asst-tool-det">
                <div v-for="step in msg.proposal.steps" :key="step.id" class="grid gap-1">
                  <div class="asst-det-meta mono">{{ step.name }}<template v-if="step.meta.providerMeta"> · {{ step.meta.providerMeta }}</template></div>
                  <pre v-if="formatArgs(step.arguments)" class="asst-det-pre">{{ formatArgs(step.arguments) }}</pre>
                </div>
              </div>
            </section>

            <!-- Quiet footer metadata (provider · model · latency · tokens · copy) -->
            <div v-if="msg.content || msg.usage" class="asst-meta">
              <ProviderIcon v-if="msg.provider" :provider="msg.provider" :size="11" />
              <span v-if="msg.provider">{{ shortModel(msg.model) || msg.provider }}</span>
              <span v-if="msg.elapsedMs" class="tabular-nums">· {{ fmtClock(msg.elapsedMs) }}</span>
              <span v-if="msg.usage" class="tabular-nums">· {{ fmtCompact(msg.usage.input_tokens) }}→{{ fmtCompact(msg.usage.output_tokens) }}</span>
              <button
                v-if="msg.content"
                type="button"
                class="asst-copy"
                :title="copiedMsgId === msg.id ? t('assistant.copied') : t('assistant.copy')"
                :aria-label="t('assistant.copy')"
                @click="copyMessage(msg)"
              >
                <UIcon :name="copiedMsgId === msg.id ? 'i-lucide-check' : 'i-lucide-copy'" class="size-3" aria-hidden="true" />
              </button>
            </div>
          </template>
        </article>

        <div v-if="chatStore.streaming" class="asst-typing" role="status">
          <UIcon name="i-lucide-loader-circle" class="size-3.5 animate-spin motion-reduce:animate-none" aria-hidden="true" />
          <span>{{ t('assistant.thinking') }}</span>
          <span v-if="liveElapsed" class="tabular-nums">{{ liveElapsed }}</span>
        </div>
      </template>

      <UAlert v-if="chatStore.error" color="error" icon="i-lucide-circle-alert" :description="chatStore.error" class="mt-2" />
    </div>

    <footer class="asst-foot">
      <div class="asst-composer-wrap">
        <ComposerMenu v-if="menuState" :items="menuState.items" :active-index="menuIndex" :mode="menuState.mode" @hover="menuIndex = $event" @pick="pickMenuItem" />

        <form class="asst-composer" @submit.prevent="submit()">
          <div v-if="contextAttached || attachedExtra.length" class="asst-ctx-row">
            <span v-if="contextAttached && activeCourseId" class="asst-ctx-pill">
              <span class="truncate">@{{ courseLabel(activeCourseId) }}</span>
              <span v-if="activeLessonId" class="asst-ctx-lesson truncate">/ {{ activeLessonId }}</span>
              <button type="button" class="asst-ctx-x" :aria-label="t('assistant.removeContext')" @click="dismissedCtxKey = ctxKey">
                <UIcon name="i-lucide-x" class="size-3" aria-hidden="true" />
              </button>
            </span>
            <span v-for="cid in attachedExtra" :key="cid" class="asst-ctx-pill">
              <span class="truncate">@{{ courseLabel(cid) }}</span>
              <button type="button" class="asst-ctx-x" :aria-label="t('assistant.removeContext')" @click="extraCourses = extraCourses.filter((x) => x !== cid)">
                <UIcon name="i-lucide-x" class="size-3" aria-hidden="true" />
              </button>
            </span>
          </div>

          <div v-if="pendingFiles.some((f) => f.previewUrl) || (pendingFiles.length && actionCtx.activeCourseId)" class="asst-pending-atts">
            <div v-if="pendingFiles.some((f) => f.previewUrl)" class="asst-pend-thumbs">
              <div v-for="att in pendingFiles.filter((f) => f.previewUrl)" :key="att.id" class="asst-pend-thumb-wrap">
                <img :src="att.previewUrl" :alt="att.name" class="asst-pend-thumb" />
                <button type="button" class="asst-ctx-x asst-thumb-x" :aria-label="t('common.close')" @click="removePending(att.id)">
                  <UIcon name="i-lucide-x" class="size-3" aria-hidden="true" />
                </button>
              </div>
            </div>
            <div v-if="pendingFiles.length && actionCtx.activeCourseId" class="asst-pend-actions">
              <select v-model="saveRole" class="asst-role-sel" :aria-label="t('assistant.roleLabel')">
                <option value="course">{{ t('assistant.roleCourse') }}</option>
                <option value="exercise">{{ t('assistant.roleExercise') }}</option>
                <option value="notes">{{ t('assistant.roleNotes') }}</option>
              </select>
              <button
                type="button"
                class="asst-save-btn"
                :disabled="savingMsgId === 'pending'"
                @click="saveFilesToCourse(pendingFiles.map((p) => p.file), actionCtx.activeCourseId!)"
              >
                <UIcon name="i-lucide-folder-plus" class="size-3" aria-hidden="true" />
                <span>{{ t('assistant.saveToCourse') }} → @{{ courseLabel(actionCtx.activeCourseId) }}</span>
              </button>
            </div>
          </div>

          <input ref="fileInputEl" type="file" multiple class="sr-only" @change="onFilePick" />

          <InlineComposer
            ref="composerRef"
            :placeholder="t('assistant.placeholder')"
            @change="onComposerChange"
            @trigger="onComposerTrigger"
            @keydown="onKeydown"
            @paste-files="onPasteFiles"
            @drop-files="(files) => { dragDepth = 0; draggingFiles = false; addFiles(files, true) }"
            @drop-course="() => { dragDepth = 0; draggingCourse = false }"
            @remove-file="(id) => removePending(id, false)"
          />

          <div class="asst-bar">
            <ModelPicker ref="modelPickerRef" :provider="target.provider" :model="target.model" @select="(p: ProviderId, m: string) => chatStore.setTarget(p, m)" />
            <div class="asst-bar-right">
              <button type="button" class="asst-ico-btn" :title="t('assistant.attachFiles')" :aria-label="t('assistant.attachFiles')" @click="fileInputEl?.click()">
                <UIcon name="i-lucide-paperclip" class="size-3.5" aria-hidden="true" />
              </button>
              <button type="button" class="asst-ico-btn" :title="t('assistant.attachContext')" :aria-label="t('assistant.attachContext')" @click="menuForce = menuForce === 'mention' ? null : 'mention'">
                <UIcon name="i-lucide-at-sign" class="size-3.5" aria-hidden="true" />
              </button>
              <button type="button" class="asst-ico-btn" :title="t('assistant.slashTrigger')" :aria-label="t('assistant.slashTrigger')" @click="menuForce = menuForce === 'slash' ? null : 'slash'">
                <UIcon name="i-lucide-slash" class="size-3.5" aria-hidden="true" />
              </button>
              <button v-if="chatStore.streaming" type="button" class="asst-send is-stop" :aria-label="t('assistant.stop')" @click="chatStore.stop()">
                <UIcon name="i-lucide-square" class="size-3" aria-hidden="true" />
              </button>
              <button v-else type="submit" class="asst-send" :disabled="draftEmpty && !pendingFiles.length" :aria-label="t('assistant.send')">
                <UIcon name="i-lucide-arrow-up" class="size-3.5" aria-hidden="true" />
              </button>
            </div>
          </div>
        </form>
      </div>
    </footer>
      </aside>
    </div>
  </Transition>
</template>

<style scoped>
.asst-dock { position: sticky; top: 0; flex: 0 0 var(--asst-w, 420px); width: var(--asst-w, 420px); height: 100vh; height: 100dvh; z-index: 40; }
.asst-dock.is-resizing, .asst-dock.is-resizing .asst-pane { transition: none !important; }
.asst-pane { position: relative; width: var(--asst-w, 420px); height: 100%; display: flex; flex-direction: column; background: var(--bg); color: var(--ink); border-left: 1px solid var(--rule); }
.asst-resize { position: absolute; top: 0; bottom: 0; left: -4px; width: 8px; cursor: col-resize; z-index: 50; touch-action: none; }
.asst-resize::after { content: ''; position: absolute; top: 0; bottom: 0; left: 4px; width: 2px; background: transparent; transition: background-color 120ms ease; }
.asst-resize:hover::after, .asst-resize:focus-visible::after, .asst-resize.is-dragging::after { background: var(--primary); }
.asst-resize:focus-visible { outline: none; }
.asst-backdrop { display: none; }
@media (max-width: 1200px) {
  .asst-backdrop { display: block; position: fixed; inset: 0; z-index: 870; background: var(--scrim); }
  .asst-dock { position: fixed; top: 0; bottom: 0; right: 0; width: min(100vw, var(--asst-w, 420px)); height: 100vh; height: 100dvh; z-index: 880; }
  .asst-pane { width: 100%; box-shadow: var(--shadow-pop); }
  .asst-resize { display: none; }
}
@media (max-width: 640px) { .asst-dock { width: 100vw; } .asst-pane { width: 100%; border-left: 0; } }

.asst-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  height: 52px;
  background: var(--surface);
  padding: 0 12px;
  flex: none;
  border-bottom: 1px solid var(--rule);
}
.asst-thread-btn { display: inline-flex; align-items: center; gap: 4px; flex: 0 1 auto; max-width: min(260px, 100%); min-width: 0; padding: 4px 6px; border: 0; border-radius: 6px; background: transparent; color: var(--ink); cursor: pointer; }
.asst-thread-btn:hover { background: var(--surface-2); }
.asst-title { font: 600 13px/1.2 var(--sans); min-width: 0; }
.asst-head-actions { display: flex; align-items: center; gap: 2px; flex: none; }
.asst-jobs-dot {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 2px 7px;
  border: 0;
  border-radius: 999px;
  background: var(--primary-soft);
  color: var(--primary);
  font: 600 11px/1.3 var(--sans);
  cursor: pointer;
  margin-right: 4px;
}

.asst-thr-pop { width: 250px; padding: 4px; display: grid; gap: 3px; background: var(--surface); border-radius: 8px; }
.asst-thr-new {
  display: flex; align-items: center; gap: 6px; width: 100%; padding: 6px 8px;
  border: 0; border-radius: 6px; background: transparent; color: var(--primary);
  font: 500 12px/1.3 var(--sans); cursor: pointer; text-align: left;
}
.asst-thr-new:hover { background: var(--primary-soft); }
.asst-thr-list { display: grid; gap: 1px; max-height: 220px; overflow-y: auto; border-top: 1px solid var(--rule); padding-top: 3px; }
.asst-thr-row { display: flex; align-items: center; gap: 2px; border-radius: 6px; }
.asst-thr-row.is-active { background: var(--surface-2); }
.asst-thr-item { flex: 1; min-width: 0; padding: 6px 8px; border: 0; background: transparent; color: var(--ink); font: 400 12px/1.3 var(--sans); text-align: left; cursor: pointer; }
.asst-thr-del { padding: 5px 6px; border: 0; background: transparent; color: var(--muted); cursor: pointer; border-radius: 5px; }
.asst-thr-del:hover { color: var(--bad); background: var(--bad-soft); }

.asst-guard {
  display: flex; align-items: center; gap: 7px; padding: 6px 14px;
  background: var(--warn-soft); color: var(--warn); font-size: 11.5px;
  border-bottom: 1px solid var(--rule);
}

.asst-body {
  flex: 1;
  overflow-y: auto;
  padding: 18px 16px 12px;
  display: flex;
  flex-direction: column;
  gap: 18px;
}

.asst-empty {
  width: min(100%, 360px);
  margin: clamp(12px, 8dvh, 84px) auto 0;
  display: grid;
  gap: 16px;
}
.asst-mark {
  display: grid;
  place-items: center;
  width: 40px;
  height: 40px;
  border-radius: var(--radius-l);
  background: var(--primary-soft);
  color: var(--primary);
  border: 1px solid var(--primary-line);
}
.asst-empty-lead {
  margin: 0 0 6px;
  font: 500 1.5rem/1.2 var(--serif);
  letter-spacing: -0.02em;
  text-wrap: balance;
}
.asst-chips {
  list-style: none;
  padding: 0;
  margin: 0;
  border-radius: var(--radius-l);
  background: var(--surface);
  border: 1px solid var(--rule);
  box-shadow: var(--shadow-xs);
}
.asst-chips li + li { border-top: 1px solid var(--rule); }
.asst-chip {
  display: flex;
  align-items: center;
  gap: 10px;
  width: 100%;
  min-height: 46px;
  padding: 10px 14px;
  border: 0;
  background: transparent;
  color: var(--ink-2);
  font: 500 var(--fs-sm)/1.4 var(--sans);
  text-align: left;
  cursor: pointer;
  transition: background-color var(--t-fast), color var(--t-fast);
}
.asst-chips li:first-child .asst-chip { border-radius: var(--radius-l) var(--radius-l) 0 0; }
.asst-chips li:last-child .asst-chip { border-bottom-left-radius: var(--radius-l); border-bottom-right-radius: var(--radius-l); }
.asst-chip:is(:hover, :focus-visible) { background: var(--primary-soft); color: var(--ink); }
.asst-chip-arr { color: var(--muted); transition: transform var(--t-fast); }
.asst-chip:is(:hover, :focus-visible) .asst-chip-arr { transform: translateX(2px); color: var(--primary); }

.asst-turn { display: flex; flex-direction: column; gap: 8px; }
.asst-turn.is-user { align-items: flex-end; }
.asst-wa-wrap { display: flex; flex-direction: column; align-items: flex-end; gap: 4px; max-width: 88%; }
.asst-wa-bubble {
  position: relative;
  min-width: 68px;
  padding: 7px 11px 5px;
  border-radius: 14px 14px 3px 14px;
  background: color-mix(in srgb, var(--primary) 15%, var(--surface));
  color: var(--ink);
  box-shadow: 0 1px 1px rgba(0, 0, 0, 0.06);
  overflow-wrap: anywhere;
}
.asst-wa-bubble::after {
  content: '';
  position: absolute;
  right: -6px;
  bottom: 0;
  width: 7px;
  height: 10px;
  background: color-mix(in srgb, var(--primary) 15%, var(--surface));
  clip-path: polygon(0 0, 0 100%, 100% 100%);
}
.asst-wa-text { font: 400 13.5px/1.45 var(--sans); white-space: pre-wrap; }
.asst-wa-foot { display: flex; justify-content: flex-end; margin-top: 2px; }
.asst-wa-time { font: 400 10px/1 var(--sans); color: var(--muted); opacity: 0.85; }
.asst-msg-atts { display: flex; flex-wrap: wrap; gap: 5px; margin-bottom: 5px; }
.asst-att-thumb { max-width: 180px; max-height: 140px; border-radius: 9px; object-fit: cover; display: block; }
.asst-att-chip {
  display: inline-flex; align-items: center; gap: 5px; max-width: 100%;
  padding: 4px 7px; border-radius: 7px; background: var(--surface);
  color: var(--ink-2); font: 500 11.5px/1.2 var(--sans);
}
.asst-att-chip.is-in-bubble { background: color-mix(in srgb, var(--surface) 75%, transparent); }
.asst-att-size { font-size: 10.5px; color: var(--muted); flex: none; }
.asst-att-save-row { display: flex; justify-content: flex-end; }
.asst-save-btn {
  display: inline-flex; align-items: center; gap: 4px; padding: 2px 8px;
  border: 1px solid var(--primary-line); border-radius: 999px;
  background: var(--primary-soft); color: var(--primary);
  font: 500 11px/1.4 var(--sans); cursor: pointer;
}
.asst-save-btn:hover { background: color-mix(in srgb, var(--primary) 18%, var(--surface)); }
.asst-save-btn:disabled { opacity: 0.5; cursor: wait; }
.asst-saved-tag { display: inline-flex; align-items: center; gap: 3px; font-size: 11px; color: var(--ok); font-weight: 500; }

.asst-drop-veil {
  position: absolute; inset: 8px; z-index: 60;
  display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 8px;
  border: 2px dashed var(--primary); border-radius: 12px;
  background: color-mix(in srgb, var(--primary-soft) 92%, var(--surface));
  color: var(--primary); font: 600 13.5px/1.2 var(--sans); pointer-events: none;
}
.asst-pending-atts {
  display: flex; flex-direction: column; gap: 5px;
  padding: 8px 10px 4px; border-bottom: 1px solid var(--rule);
}
.asst-pend-item {
  display: flex; align-items: center; gap: 6px; padding: 3px 6px;
  border-radius: 6px; background: var(--surface-2); font-size: 11.5px; color: var(--ink-2);
}
.asst-pend-thumb { width: 26px; height: 26px; border-radius: 4px; object-fit: cover; flex: none; }
.asst-pend-name { flex: 1; min-width: 0; font-weight: 500; }
.asst-pend-actions { display: flex; align-items: center; gap: 6px; justify-content: flex-end; }
.asst-role-sel {
  padding: 2px 6px; border-radius: 5px; border: 1px solid var(--rule);
  background: var(--bg); color: var(--ink-2); font: 500 11px/1.3 var(--sans);
}

.asst-think-head {
  display: inline-flex; align-items: center; gap: 4px; padding: 2px 0;
  border: 0; background: transparent; color: var(--muted);
  font: 500 12px/1.3 var(--sans); cursor: pointer;
}
.asst-think-head:hover { color: var(--ink); }
.asst-think-body {
  margin: 4px 0 0 5px; padding: 2px 0 2px 11px;
  border-left: 1.5px solid var(--rule-strong);
  max-height: 200px; overflow-y: auto; white-space: pre-wrap; overflow-wrap: anywhere;
  font: 400 11.5px/1.5 var(--mono); color: var(--muted);
}

.asst-acts { list-style: none; margin: 0; padding: 0; display: grid; gap: 2px; }
.asst-act-line { display: flex; align-items: center; gap: 4px; font-size: 11.5px; color: var(--muted); }

.asst-tools { display: grid; gap: 3px; }
.asst-tool.is-err .asst-tool-row { color: var(--bad); }
.asst-tool-row { display: flex; align-items: center; gap: 6px; font-size: 12px; color: var(--muted); padding: 1px 0; }
.asst-tool-name { color: var(--ink-2); font-weight: 500; flex: 1; min-width: 0; }
.asst-tool-sum { flex: 0 1 auto; min-width: 0; color: var(--bad); }
.asst-det-meta { font-size: 11px; color: var(--muted); overflow-wrap: anywhere; }
.asst-link-btn {
  flex: none; padding: 0 3px; border: 0; background: transparent;
  color: var(--primary); font: 500 11px/1.3 var(--sans); cursor: pointer;
}
.asst-link-btn.muted { color: var(--muted); }
.asst-link-btn:hover { text-decoration: underline; }
.asst-muted-it { flex: none; font-size: 11px; font-style: italic; color: var(--muted); }
.asst-tool-det { margin: 4px 0 2px 6px; padding-left: 10px; border-left: 1.5px solid var(--rule); display: grid; gap: 4px; }
.asst-det-pre {
  margin: 0; padding: 6px 8px; border-radius: 6px; background: var(--surface-2);
  max-height: 150px; overflow: auto; font: 400 11px/1.45 var(--mono); color: var(--ink-2);
}

.asst-md { font: 400 13.5px/1.6 var(--sans); color: var(--ink); overflow-wrap: anywhere; }
.asst-md :deep(p:first-child) { margin-top: 0; }
.asst-md :deep(p:last-child) { margin-bottom: 0; }
.asst-md :deep(a) { color: var(--primary); text-decoration: underline; text-underline-offset: 2px; }
.asst-md :deep(a:hover) { opacity: 0.85; }
.asst-md :deep(h1),
.asst-md :deep(h2),
.asst-md :deep(h3) { margin: 14px 0 6px; font-weight: 600; line-height: 1.3; color: var(--ink); }
.asst-md :deep(h1) { font-size: 1.15em; }
.asst-md :deep(h2) { font-size: 1.05em; }
.asst-md :deep(h3) { font-size: 1em; }
.asst-md :deep(ul),
.asst-md :deep(ol) { margin: 6px 0; padding-left: 20px; }
.asst-md :deep(li) { margin: 2px 0; }
.asst-md :deep(blockquote) { margin: 8px 0; padding: 2px 0 2px 12px; border-left: 2px solid var(--rule-strong); color: var(--ink-2); }
.asst-md :deep(hr) { margin: 12px 0; border: 0; border-top: 1px solid var(--rule); }
.asst-md :deep(table) { width: 100%; border-collapse: collapse; margin: 8px 0; font-size: 12.5px; display: block; overflow-x: auto; }
.asst-md :deep(th),
.asst-md :deep(td) { padding: 5px 8px; border: 1px solid var(--rule); text-align: left; }
.asst-md :deep(th) { background: var(--surface-2); font-weight: 600; }
.asst-md :deep(:not(pre) > code) {
  padding: 1px 5px; border-radius: 4px; background: var(--surface-2);
  font: 500 0.88em/1.3 var(--mono); color: var(--ink);
}
.asst-md :deep(.code-block) { margin: 8px 0; border-radius: 8px; border: 1px solid var(--rule); overflow: hidden; }
.asst-md :deep(pre) { margin: 0; overflow-x: auto; font: 400 12px/1.5 var(--mono); }

.asst-prop {
  border-left: 2px solid var(--primary);
  background: var(--surface);
  padding: 10px 12px;
  border-radius: 0 7px 7px 0;
  display: grid;
  gap: 8px;
}
.asst-prop.is-danger { border-left-color: var(--bad); background: var(--bad-soft); }
.asst-prop.is-resolved { opacity: 0.72; }
.asst-prop-head { display: flex; align-items: center; gap: 8px; font: 600 12.5px/1.2 var(--sans); color: var(--ink); }
.asst-prop.is-danger .asst-prop-head { color: var(--bad); }
.asst-prop-state { margin-left: auto; font: 500 11px/1 var(--sans); color: var(--muted); }
.asst-prop-steps { list-style: none; margin: 0; padding: 0; display: grid; gap: 6px; }
.asst-step-label { display: flex; align-items: flex-start; gap: 8px; cursor: pointer; }
.asst-step-label input { margin-top: 2px; }
.asst-step-name { display: block; font: 500 12.5px/1.3 var(--sans); color: var(--ink); }
.asst-step-name.is-danger { color: var(--bad); }
.asst-step-detail { display: block; font-size: 12px; color: var(--ink-2); }
.asst-step-meta { display: block; font-size: 11px; color: var(--muted); overflow-wrap: anywhere; }
.asst-prop-actions { display: flex; align-items: center; gap: 6px; }

.asst-meta {
  display: flex; align-items: center; gap: 5px;
  font: 400 11px/1.2 var(--sans); color: var(--muted);
  opacity: 0.75; transition: opacity 120ms ease;
}
.asst-turn:hover .asst-meta { opacity: 1; }
.asst-copy {
  margin-left: auto; padding: 2px 4px; border: 0; border-radius: 4px;
  background: transparent; color: var(--muted); cursor: pointer;
}
.asst-copy:hover { color: var(--ink); background: var(--surface-2); }

.asst-typing { display: inline-flex; align-items: center; gap: 7px; font-size: 12px; color: var(--muted); }

.asst-foot { padding: 8px 12px 12px; flex: none; }
.asst-composer-wrap { position: relative; }
.asst-composer {
  display: flex;
  flex-direction: column;
  border-radius: var(--radius-xl);
  border: 1px solid var(--rule);
  background: var(--surface);
  box-shadow: var(--shadow-s);
  transition: border-color 140ms ease, box-shadow 140ms ease;
}
.asst-composer:focus-within {
  border-color: var(--primary);
  box-shadow: 0 0 0 3px var(--primary-soft), var(--shadow-s);
}
.asst-ctx-row { display: flex; flex-wrap: wrap; gap: 4px; padding: 8px 10px 0; }
.asst-ctx-pill {
  display: inline-flex; align-items: center; gap: 3px; max-width: 100%;
  padding: 1px 6px; border-radius: 5px; background: var(--surface-2);
  color: var(--ink-2); font: 500 11px/1.5 var(--sans);
}
.asst-ctx-lesson { color: var(--muted); }
.asst-ctx-x { display: inline-grid; place-items: center; margin-left: 2px; padding: 0; border: 0; background: transparent; color: var(--muted); cursor: pointer; }
.asst-ctx-x:hover { color: var(--ink); }
.asst-input {
  width: 100%; min-width: 0; resize: none; max-height: 180px;
  padding: 10px 12px 6px; border: 0; background: transparent;
  color: var(--ink); font: 400 13.5px/1.45 var(--sans); outline: none;
}
.asst-inline-chip {
  display: inline-flex;
  align-items: center;
  gap: 2px;
  padding: 0 5px;
  margin: 0 1px;
  border-radius: 5px;
  font: 500 12px/1.45 var(--sans);
  vertical-align: baseline;
  white-space: nowrap;
}
.asst-inline-chip.is-course {
  background: color-mix(in srgb, var(--chip-accent, var(--primary)) 18%, var(--surface));
  border: 1px solid color-mix(in srgb, var(--chip-accent, var(--primary)) 40%, var(--rule));
  color: var(--ink);
}
.asst-inline-chip.is-file {
  background: var(--surface);
  border: 1px solid var(--rule-strong);
  color: var(--ink);
}
.asst-pend-thumbs { display: flex; flex-wrap: wrap; gap: 6px; }
.asst-pend-thumb-wrap { position: relative; }
.asst-thumb-x {
  position: absolute; top: -4px; right: -4px;
  width: 16px; height: 16px; border-radius: 999px;
  background: var(--surface); border: 1px solid var(--rule-strong); color: var(--ink);
}
.asst-bar { display: flex; align-items: center; justify-content: space-between; gap: 6px; min-width: 0; padding: 4px 8px 7px; }
.asst-bar-right { display: flex; align-items: center; gap: 4px; flex: none; }
.asst-ico-btn {
  display: inline-grid; place-items: center; width: 32px; height: 32px;
  border: 1px solid transparent; border-radius: var(--radius-m);
  background: transparent; color: var(--ink-2); cursor: pointer;
  transition: background-color 120ms ease, border-color 120ms ease, color 120ms ease;
}
.asst-ico-btn :deep(svg),
.asst-ico-btn :deep(.iconify) { color: currentColor; }
.asst-ico-btn:hover { background: var(--surface-3); border-color: var(--rule-strong); color: var(--ink); }
.asst-send {
  display: inline-grid; place-items: center; width: 32px; height: 32px;
  border: 0; border-radius: 50%; background: var(--primary); color: var(--primary-ink); cursor: pointer;
  margin-left: 2px; transition: opacity 120ms ease;
}
.asst-send:disabled { opacity: 0.35; cursor: not-allowed; }
.asst-send.is-stop { background: var(--bad); color: var(--bg); }
@media (pointer: coarse) {
  .asst-ico-btn, .asst-send { width: 40px; height: 40px; }
  .asst-thread-btn { min-height: 40px; }
}
@media (prefers-reduced-motion: reduce) {
  .asst-resize::after, .asst-chip, .asst-chip-arr { transition: none; }
}
</style>
