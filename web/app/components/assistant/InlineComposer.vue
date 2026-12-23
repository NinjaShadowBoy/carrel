<script setup lang="ts">
// Inline rich composer supporting editable text mixed with non-editable @course and file chips
// inside a single sentence (Codex / T3 Code / Claude style). Strictly DOM-constructed (no v-html).
import { computed, onBeforeUnmount, onMounted, ref } from 'vue'
import { hasCourseDrag, readCourseDrag, type CourseDragPayload } from '~/lib/drag'
import type { ChatInlineSegment } from '~/stores/chat'

export interface InlineTrigger {
  mode: 'slash' | 'mention'
  query: string
}

const props = defineProps<{
  placeholder: string
  disabled?: boolean
}>()

const emit = defineEmits<{
  change: [snapshot: { text: string; isEmpty: boolean }]
  trigger: [state: InlineTrigger | null]
  keydown: [ev: KeyboardEvent]
  pasteFiles: [files: File[]]
  dropCourse: [payload: CourseDragPayload]
  dropFiles: [files: File[]]
  removeFile: [fileId: string]
}>()

const editorEl = ref<HTMLDivElement | null>(null)
const isEmpty = ref(true)
const courseDragOver = ref(false)
let savedRange: Range | null = null
let activeTrigger: { mode: 'slash' | 'mention'; node: Text; startOffset: number; endOffset: number } | null = null

const hasContent = computed(() => !isEmpty.value)

function saveSelection() {
  const sel = window.getSelection()
  const el = editorEl.value
  if (!sel || !el || sel.rangeCount === 0) return
  const range = sel.getRangeAt(0)
  if (el.contains(range.commonAncestorContainer)) {
    savedRange = range.cloneRange()
  }
}

function getWorkingRange(): Range | null {
  const el = editorEl.value
  if (!el) return null
  const sel = window.getSelection()
  if (sel && sel.rangeCount > 0) {
    const cur = sel.getRangeAt(0)
    if (el.contains(cur.commonAncestorContainer)) return cur
  }
  if (savedRange && el.contains(savedRange.commonAncestorContainer)) {
    return savedRange.cloneRange()
  }
  const end = document.createRange()
  end.selectNodeContents(el)
  end.collapse(false)
  return end
}

function setCaretAfter(node: Node) {
  const sel = window.getSelection()
  const el = editorEl.value
  if (!sel || !el) return
  const range = document.createRange()
  range.setStartAfter(node)
  range.collapse(true)
  sel.removeAllRanges()
  sel.addRange(range)
  savedRange = range.cloneRange()
}

function createChip(kind: 'course' | 'file', id: string, label: string, color?: string): HTMLSpanElement {
  const chip = document.createElement('span')
  chip.className = `ic-chip is-${kind}`
  chip.contentEditable = 'false'
  chip.dataset.chipKind = kind
  chip.dataset.chipId = id
  chip.dataset.chipLabel = label
  if (color && kind === 'course') {
    chip.style.setProperty('--chip-accent', color)
  }

  const glyph = document.createElement('span')
  glyph.className = 'ic-chip-glyph'
  glyph.setAttribute('aria-hidden', 'true')
  glyph.textContent = kind === 'course' ? '@' : '📎'
  chip.appendChild(glyph)

  const txt = document.createElement('span')
  txt.className = 'ic-chip-label'
  txt.textContent = label
  chip.appendChild(txt)

  const rm = document.createElement('button')
  rm.type = 'button'
  rm.className = 'ic-chip-x'
  rm.tabIndex = -1
  rm.setAttribute('aria-label', `Remove ${label}`)
  rm.textContent = '×'
  rm.addEventListener('mousedown', (ev) => {
    ev.preventDefault()
    ev.stopPropagation()
  })
  rm.addEventListener('click', (ev) => {
    ev.preventDefault()
    ev.stopPropagation()
    chip.remove()
    if (kind === 'file') emit('removeFile', id)
    syncAndEmit()
    editorEl.value?.focus()
  })
  chip.appendChild(rm)
  return chip
}

function readNodeSegments(node: Node, out: ChatInlineSegment[]) {
  if (node.nodeType === Node.TEXT_NODE) {
    const val = node.nodeValue ?? ''
    if (val) out.push({ kind: 'text', text: val })
    return
  }
  if (!(node instanceof HTMLElement)) return
  const kind = node.dataset.chipKind
  const id = node.dataset.chipId
  const label = node.dataset.chipLabel
  if ((kind === 'course' || kind === 'file') && id && label) {
    out.push({ kind, id, label })
    return
  }
  if (node.tagName === 'BR') {
    out.push({ kind: 'text', text: '\n' })
    return
  }
  const isBlock = node.tagName === 'DIV' || node.tagName === 'P'
  if (isBlock && out.length > 0) {
    const last = out[out.length - 1]
    if (!last || last.kind !== 'text' || !last.text.endsWith('\n')) {
      out.push({ kind: 'text', text: '\n' })
    }
  }
  for (const child of Array.from(node.childNodes)) {
    readNodeSegments(child, out)
  }
}

function coalesceSegments(raw: ChatInlineSegment[]): ChatInlineSegment[] {
  const merged: ChatInlineSegment[] = []
  for (const seg of raw) {
    if (seg.kind === 'text') {
      const prev = merged[merged.length - 1]
      if (prev && prev.kind === 'text') {
        prev.text += seg.text
      } else {
        merged.push({ kind: 'text', text: seg.text })
      }
    } else {
      merged.push(seg)
    }
  }
  return merged
}

function segmentsToText(segments: ChatInlineSegment[]): string {
  return segments
    .map((s) => {
      if (s.kind === 'text') return s.text
      if (s.kind === 'course') return `@${s.label}`
      return `[${s.label}]`
    })
    .join('')
}

function getSnapshot() {
  const el = editorEl.value
  const raw: ChatInlineSegment[] = []
  if (el) {
    for (const child of Array.from(el.childNodes)) readNodeSegments(child, raw)
  }
  const segments = coalesceSegments(raw)
  const text = segmentsToText(segments)
  const courseIds: string[] = []
  const fileIds: string[] = []
  for (const seg of segments) {
    if (seg.kind === 'course' && !courseIds.includes(seg.id)) courseIds.push(seg.id)
    if (seg.kind === 'file' && !fileIds.includes(seg.id)) fileIds.push(seg.id)
  }
  return {
    text,
    segments,
    courseIds,
    fileIds,
    isEmpty: text.trim().length === 0 && courseIds.length === 0 && fileIds.length === 0,
  }
}

function detectTrigger(): InlineTrigger | null {
  activeTrigger = null
  const el = editorEl.value
  const sel = window.getSelection()
  if (!el || !sel || sel.rangeCount === 0 || !sel.isCollapsed) return null
  const range = sel.getRangeAt(0)
  if (!el.contains(range.startContainer)) return null
  if (range.startContainer.nodeType !== Node.TEXT_NODE) return null

  const textNode = range.startContainer as Text
  const before = (textNode.nodeValue ?? '').slice(0, range.startOffset)

  // Slash commands only trigger at the very start of an otherwise empty message.
  const fullBefore = getSnapshot().text
  if (fullBefore === before && /^\/([^\s]*)$/.test(before)) {
    const q = before.slice(1)
    activeTrigger = { mode: 'slash', node: textNode, startOffset: 0, endOffset: range.startOffset }
    return { mode: 'slash', query: q }
  }

  const atMatch = /(?:^|\s)@([^\s@]*)$/.exec(before)
  if (atMatch) {
    const query = atMatch[1] ?? ''
    const atIndex = before.lastIndexOf('@')
    activeTrigger = { mode: 'mention', node: textNode, startOffset: atIndex, endOffset: range.startOffset }
    return { mode: 'mention', query }
  }
  return null
}

function syncAndEmit() {
  const snap = getSnapshot()
  isEmpty.value = snap.isEmpty
  saveSelection()
  emit('change', { text: snap.text, isEmpty: snap.isEmpty })
  emit('trigger', detectTrigger())
}

function insertChip(kind: 'course' | 'file', id: string, label: string, color?: string, replaceTrigger = false) {
  const el = editorEl.value
  if (!el) return
  el.focus()

  let range: Range | null = null
  if (replaceTrigger && activeTrigger && el.contains(activeTrigger.node)) {
    range = document.createRange()
    range.setStart(activeTrigger.node, activeTrigger.startOffset)
    range.setEnd(activeTrigger.node, activeTrigger.endOffset)
    range.deleteContents()
    activeTrigger = null
  } else {
    range = getWorkingRange()
    if (!range) return
    range.deleteContents()
  }

  const chip = createChip(kind, id, label, color)
  const spaceAfter = document.createTextNode(' ')
  range.insertNode(spaceAfter)
  range.insertNode(chip)
  setCaretAfter(spaceAfter)
  syncAndEmit()
}

function insertChipAtPoint(clientX: number, clientY: number, kind: 'course' | 'file', id: string, label: string, color?: string) {
  const el = editorEl.value
  if (!el) return
  el.focus()
  let range: Range | null = null
  const doc = document as Document & {
    caretPositionFromPoint?: (x: number, y: number) => { offsetNode: Node; offset: number } | null
    caretRangeFromPoint?: (x: number, y: number) => Range | null
  }
  if (typeof doc.caretRangeFromPoint === 'function') {
    const r = doc.caretRangeFromPoint(clientX, clientY)
    if (r && el.contains(r.startContainer)) range = r
  } else if (typeof doc.caretPositionFromPoint === 'function') {
    const pos = doc.caretPositionFromPoint(clientX, clientY)
    if (pos && el.contains(pos.offsetNode)) {
      range = document.createRange()
      range.setStart(pos.offsetNode, pos.offset)
      range.collapse(true)
    }
  }
  if (!range) range = getWorkingRange()
  if (!range) return

  // Ensure a clean space before if dropping directly after non-whitespace text.
  const needsSpaceBefore =
    range.startContainer.nodeType === Node.TEXT_NODE &&
    range.startOffset > 0 &&
    !/\s$/.test((range.startContainer.nodeValue ?? '').slice(0, range.startOffset))

  const chip = createChip(kind, id, label, color)
  const spaceAfter = document.createTextNode(' ')
  range.insertNode(spaceAfter)
  range.insertNode(chip)
  if (needsSpaceBefore) {
    range.insertNode(document.createTextNode(' '))
  }
  setCaretAfter(spaceAfter)
  syncAndEmit()
}

function removeFileChip(fileId: string) {
  const el = editorEl.value
  if (!el) return
  const chip = el.querySelector(`[data-chip-kind="file"][data-chip-id="${CSS.escape(fileId)}"]`)
  if (chip) {
    chip.remove()
    syncAndEmit()
  }
}

function clear() {
  const el = editorEl.value
  if (!el) return
  el.textContent = ''
  activeTrigger = null
  savedRange = null
  isEmpty.value = true
  emit('change', { text: '', isEmpty: true })
  emit('trigger', null)
}

function setText(val: string) {
  const el = editorEl.value
  if (!el) return
  el.textContent = val
  activeTrigger = null
  const range = document.createRange()
  range.selectNodeContents(el)
  range.collapse(false)
  const sel = window.getSelection()
  if (sel) {
    sel.removeAllRanges()
    sel.addRange(range)
    savedRange = range.cloneRange()
  }
  syncAndEmit()
}

function focus() {
  const el = editorEl.value
  if (!el) return
  el.focus()
  const range = getWorkingRange()
  const sel = window.getSelection()
  if (range && sel) {
    sel.removeAllRanges()
    sel.addRange(range)
  }
}

function onInput() {
  syncAndEmit()
}

function onKeyup() {
  saveSelection()
  emit('trigger', detectTrigger())
}

function onMouseup() {
  saveSelection()
  emit('trigger', detectTrigger())
}

function onPaste(ev: ClipboardEvent) {
  const files = ev.clipboardData?.files
  if (files?.length) {
    ev.preventDefault()
    emit('pasteFiles', Array.from(files))
    return
  }
  const text = ev.clipboardData?.getData('text/plain')
  if (text !== undefined) {
    ev.preventDefault()
    const range = getWorkingRange()
    if (!range) return
    range.deleteContents()
    const node = document.createTextNode(text)
    range.insertNode(node)
    setCaretAfter(node)
    syncAndEmit()
  }
}

function onKeydown(ev: KeyboardEvent) {
  // Handle Backspace cleanly when immediately after a non-editable chip.
  if (ev.key === 'Backspace') {
    const sel = window.getSelection()
    const el = editorEl.value
    if (sel && el && sel.isCollapsed && sel.rangeCount > 0) {
      const range = sel.getRangeAt(0)
      let prevChip: HTMLElement | null = null
      if (range.startContainer.nodeType === Node.TEXT_NODE && range.startOffset === 0) {
        const prev = range.startContainer.previousSibling
        if (prev instanceof HTMLElement && prev.dataset.chipKind) prevChip = prev
      } else if (range.startContainer === el && range.startOffset > 0) {
        const prev = el.childNodes[range.startOffset - 1]
        if (prev instanceof HTMLElement && prev.dataset.chipKind) prevChip = prev
      }
      if (prevChip) {
        ev.preventDefault()
        const kind = prevChip.dataset.chipKind
        const id = prevChip.dataset.chipId
        prevChip.remove()
        if (kind === 'file' && id) emit('removeFile', id)
        syncAndEmit()
        return
      }
    }
  }
  emit('keydown', ev)
  // Keep vertical caret navigation local without canceling the browser action.
  if (ev.key === 'ArrowUp' || ev.key === 'ArrowDown') ev.stopPropagation()
}

function onDragOver(ev: DragEvent) {
  if (hasCourseDrag(ev.dataTransfer)) {
    ev.preventDefault()
    courseDragOver.value = true
  }
}

function onDragLeave() {
  courseDragOver.value = false
}

function onDrop(ev: DragEvent) {
  courseDragOver.value = false
  const course = readCourseDrag(ev.dataTransfer)
  if (course) {
    ev.preventDefault()
    ev.stopPropagation()
    insertChipAtPoint(ev.clientX, ev.clientY, 'course', course.id, course.label, course.color)
    emit('dropCourse', course)
    return
  }
  if (ev.dataTransfer?.files?.length) {
    ev.preventDefault()
    ev.stopPropagation()
    emit('dropFiles', Array.from(ev.dataTransfer.files))
  }
}

function onFocusOut() {
  saveSelection()
}

onMounted(() => {
  syncAndEmit()
})

onBeforeUnmount(() => {
  savedRange = null
  activeTrigger = null
})

defineExpose({
  insertCourse: (id: string, label: string, color?: string, replaceTrigger = false) =>
    insertChip('course', id, label, color, replaceTrigger),
  insertCourseAtPoint: (x: number, y: number, id: string, label: string, color?: string) =>
    insertChipAtPoint(x, y, 'course', id, label, color),
  insertFile: (id: string, label: string) => insertChip('file', id, label),
  removeFileChip,
  clear,
  setText,
  focus,
  getSnapshot,
  hasContent,
})
</script>

<template>
  <div class="ic-wrap" :class="{ 'is-course-drag': courseDragOver }">
    <div
      ref="editorEl"
      class="ic-editor"
      :contenteditable="!props.disabled"
      role="textbox"
      aria-multiline="true"
      :aria-label="props.placeholder"
      :data-placeholder="props.placeholder"
      :data-empty="isEmpty ? 'true' : 'false'"
      spellcheck="true"
      @input="onInput"
      @keyup="onKeyup"
      @mouseup="onMouseup"
      @keydown="onKeydown"
      @paste="onPaste"
      @dragover="onDragOver"
      @dragleave="onDragLeave"
      @drop="onDrop"
      @blur="onFocusOut"
    />
  </div>
</template>

<style scoped>
.ic-wrap {
  position: relative;
  min-width: 0;
  border-radius: 9px 9px 0 0;
  transition: background-color 120ms ease;
}
.ic-wrap.is-course-drag {
  background: color-mix(in srgb, var(--primary-soft) 75%, transparent);
}
.ic-editor {
  width: 100%;
  min-width: 0;
  min-height: 40px;
  max-height: 180px;
  overflow-y: auto;
  padding: 10px 12px 6px;
  color: var(--ink);
  font: 400 13.5px/1.6 var(--sans);
  outline: none;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  cursor: text;
}
.ic-editor[data-empty="true"]::before {
  content: attr(data-placeholder);
  color: var(--muted);
  pointer-events: none;
  display: block;
  white-space: normal;
}

.ic-editor :deep(.ic-chip) {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  max-width: 100%;
  padding: 0 4px 0 5px;
  margin: 0 1px;
  border-radius: 6px;
  font: 500 12.5px/1.45 var(--sans);
  vertical-align: baseline;
  user-select: none;
  white-space: nowrap;
}
.ic-editor :deep(.ic-chip.is-course) {
  background: color-mix(in srgb, var(--chip-accent, var(--primary)) 14%, var(--surface-2));
  border: 1px solid color-mix(in srgb, var(--chip-accent, var(--primary)) 38%, var(--rule));
  color: var(--ink);
}
.ic-editor :deep(.ic-chip.is-file) {
  background: var(--surface-2);
  border: 1px solid var(--rule-strong);
  color: var(--ink);
}
.ic-editor :deep(.ic-chip-glyph) {
  font-size: 11px;
  opacity: 0.85;
}
.ic-editor :deep(.ic-chip-label) {
  min-width: 0;
  max-width: min(180px, 55vw);
  overflow: hidden;
  text-overflow: ellipsis;
}
.ic-editor :deep(.ic-chip-x) {
  display: inline-grid;
  place-items: center;
  width: 14px;
  height: 14px;
  margin-left: 1px;
  padding: 0;
  border: 0;
  border-radius: 4px;
  background: transparent;
  color: var(--muted);
  font: 600 12px/1 var(--sans);
  cursor: pointer;
}
.ic-editor :deep(.ic-chip-x:hover) {
  background: var(--surface-3);
  color: var(--ink);
}
@media (pointer: coarse) {
  .ic-editor { min-height: 44px; font-size: 16px; }
  .ic-editor :deep(.ic-chip-x) { width: 22px; height: 22px; }
}
</style>
