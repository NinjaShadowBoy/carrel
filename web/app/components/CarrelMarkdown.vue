<script setup lang="ts">
// Renders Carrel Markdown and mounts the interactive blocks (quiz, diagram)
// into their placeholders. Emits `rendered` with the root element each time
// the DOM is rebuilt, so the lesson reader can (re)apply highlights.
import { computed, defineAsyncComponent, getCurrentInstance, h, nextTick, onBeforeUnmount, onMounted, ref, render, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import type { Lang, QuizBlock } from '../api/types'
import { renderCarrel, type AlertType, type TocEntry } from '../lib/markdown'
import DiagramFigure from './lesson/DiagramFigure.vue'
import QuizBlockView from './lesson/QuizBlockView.vue'
import ImageLightbox from './ui/ImageLightbox.vue'
import type { QuizCtx } from './lesson/quiz'
import { reportError } from '../stores/toasts'

const anatomyViews = {
  // #slice anatomy
  interactive: () => import('./lesson/AnatomyFigure.vue'),
  // #end anatomy
  table: () => import('./lesson/AnatomyTable.vue'),
}
const AnatomyFigure = defineAsyncComponent(
  // #slice anatomy
  anatomyViews.interactive ??
  // #end anatomy
  anatomyViews.table,
)

const props = withDefaults(
  defineProps<{
    source: string
    course: string
    lesson?: string
    quiz?: QuizCtx | null
    compact?: boolean
    lang?: Lang
    /** id prefix; when set, `##` sections are collapsible and listed in `toc`. */
    sections?: string
  }>(),
  { lesson: undefined, quiz: null, compact: false, lang: undefined, sections: undefined },
)
const emit = defineEmits<{ rendered: [root: HTMLElement, toc: TocEntry[], quizzes: QuizBlock[]] }>()
const { t } = useI18n()
const inst = getCurrentInstance()!
const root = ref<HTMLElement | null>(null)
const lightbox = ref<{ src: string; alt: string } | null>(null)
const lightboxOpen = computed({
  get: () => lightbox.value !== null,
  set: (v: boolean) => { if (!v) lightbox.value = null },
})
let hosts: HTMLElement[] = []

// A lesson body starts with "# Title", which the reader already shows in its
// header; drop it there so the title is not printed twice.
const body = computed(() =>
  props.lesson && !props.compact ? (props.source ?? '').replace(/^\s*# [^\n]*\n/, '') : props.source,
)

const out = computed(() =>
  renderCarrel(body.value, {
    course: props.course,
    lesson: props.lesson,
    alertLabel: (a: AlertType) => t(`alert.${a}`),
    copyLabel: t('lesson.copyCode'),
    collapseSectionLabel: t('lesson.collapseSection'),
    sections: props.sections,
  }),
)

// Copy button of a code block or zoomable prose image click.
async function onProseClick(ev: MouseEvent) {
  const target = ev.target as HTMLElement
  const btn = target.closest?.<HTMLButtonElement>('[data-copy-code]')
  if (btn) {
    const code = btn.closest('.code-block')?.querySelector('code')
    if (!code) return
    try {
      await navigator.clipboard.writeText(code.textContent?.replace(/\n$/, '') ?? '')
      btn.setAttribute('data-copied', '')
      window.setTimeout(() => btn.removeAttribute('data-copied'), 1500)
    } catch (e) {
      reportError(e)
    }
    return
  }
  const img = target.closest?.<HTMLImageElement>('img')
  if (img && !img.closest('[data-carrel-block]') && !img.closest('a')) {
    lightbox.value = { src: img.currentSrc || img.src, alt: img.alt || '' }
  }
}

// Selecting text inside a section title must not fold the section.
function onSummaryClick(ev: MouseEvent) {
  if (!(ev.target as HTMLElement).closest?.('summary')) return
  const s = window.getSelection()
  if (s && !s.isCollapsed) ev.preventDefault()
}

function unmountBlocks() {
  for (const el of hosts) render(null, el)
  hosts = []
}

function mountBlocks() {
  unmountBlocks()
  const el = root.value
  if (!el) return
  el.querySelectorAll<HTMLElement>('[data-carrel-block]').forEach((host) => {
    const b = out.value.blocks[Number(host.dataset.index)]
    if (!b) return
    const vnode =
      b.type === 'quiz'
        ? h(QuizBlockView, { quiz: b.data, ctx: props.quiz, course: props.course })
        : b.type === 'diagram'
          ? h(DiagramFigure, { diagram: b.data, course: props.course, lesson: props.lesson, lang: props.lang })
          : b.type === 'anatomy'
            ? h(AnatomyFigure, { model: b.data })
            : h('div', [t('lesson.blockError', { kind: b.kind, message: b.message }), h('pre', b.raw)])
    vnode.appContext = inst.appContext
    render(vnode, host)
    hosts.push(host)
  })
  emit('rendered', el, out.value.toc, out.value.blocks.flatMap(b => b.type === 'quiz' ? [b.data] : []))
}

watch(
  [out, () => props.lang],
  async () => {
    unmountBlocks()
    await nextTick()
    mountBlocks()
  },
)
onMounted(mountBlocks)
onBeforeUnmount(unmountBlocks)
defineExpose({ root })
</script>

<template>
  <div ref="root" class="prose" :class="{ compact }" :lang="lang" @click.capture="onSummaryClick" @click="onProseClick" v-html="out.html"></div>
  <ImageLightbox v-model:open="lightboxOpen" :src="lightbox?.src ?? ''" :alt="lightbox?.alt ?? ''" />
</template>

<style scoped>
.prose :deep(.table-wrap), .prose :deep(.code-block pre) { overscroll-behavior-x: contain; scrollbar-width: thin; }
.prose :deep(.table-wrap) { max-width: 100%; }
.prose :deep(img) { cursor: zoom-in; }
.prose :deep(.cb-copy) { transition: color 150ms ease, background-color 150ms ease, transform 150ms ease; }
.prose :deep(.cb-copy:active) { transform: scale(.94); }
@media (prefers-reduced-motion: reduce) { .prose :deep(.cb-copy) { transition: none; } }
</style>
