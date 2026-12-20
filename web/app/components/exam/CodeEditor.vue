<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import type { Compartment, Extension } from '@codemirror/state'
import type { EditorView } from '@codemirror/view'
import { resolveCodeLang } from '~/lib/codeLangs'
import { confirmDialog } from '~/stores/confirm'

const props = withDefaults(defineProps<{
  modelValue?: string
  language?: string
  filename?: string
  starterCode?: string
  readonly?: boolean
  id?: string
  placeholder?: string
  minRows?: number
}>(), {
  modelValue: '',
  language: undefined,
  filename: undefined,
  starterCode: undefined,
  readonly: false,
  id: undefined,
  placeholder: undefined,
  minRows: 6,
})

const emit = defineEmits<{
  'update:modelValue': [value: string]
  change: []
}>()

const { t } = useI18n()
const host = ref<HTMLElement | null>(null)
const plainText = ref(false)
const loadFailed = ref(false)
const ready = ref(false)

let view: EditorView | null = null
let wrapComp: Compartment | null = null
let lineWrapExt: Extension | null = null
let mq: MediaQueryList | null = null
let disposed = false
let applyingExternal = false

const langSpec = computed(() => resolveCodeLang(props.language))
const langLabel = computed(() => langSpec.value?.label || props.language || '')
const showReset = computed(
  () => !props.readonly && props.starterCode != null && props.starterCode.length > 0 && props.modelValue !== props.starterCode,
)
const showHeader = computed(() => !!(props.filename || langLabel.value || showReset.value || !props.readonly))
const minHeightPx = computed(() => Math.max(props.readonly ? 36 : 120, props.minRows * 22))
const SYMBOLS = [
  { key: 'tab', label: 'Tab', insert: '\t' },
  { key: 'braces', label: '{ }', insert: '{}', back: 1 },
  { key: 'parens', label: '( )', insert: '()', back: 1 },
  { key: 'brackets', label: '[ ]', insert: '[]', back: 1 },
  { key: 'semi', label: ';', insert: ';' },
]

function updateValue(next: string) {
  if (next === props.modelValue) return
  emit('update:modelValue', next)
  emit('change')
}

function handleMediaChange() {
  if (!view || !wrapComp || !lineWrapExt || !mq) return
  view.dispatch({ effects: wrapComp.reconfigure(mq.matches ? lineWrapExt : []) })
}

async function mountEditor() {
  if (disposed || plainText.value || !host.value || view) return
  try {
    const [stateMod, viewMod, cmdMod, langMod, autoMod, hlMod, loadedLang] = await Promise.all([
      import('@codemirror/state'),
      import('@codemirror/view'),
      import('@codemirror/commands'),
      import('@codemirror/language'),
      import('@codemirror/autocomplete'),
      import('@lezer/highlight'),
      langSpec.value ? langSpec.value.load().catch(() => null) : Promise.resolve(null),
    ])
    if (disposed || plainText.value || !host.value || view) return

    const { Compartment, EditorState } = stateMod
    const { EditorView, highlightActiveLine, highlightActiveLineGutter, keymap, lineNumbers, placeholder: cmPlaceholder } = viewMod
    const { defaultKeymap, history, historyKeymap, indentWithTab, temporarilySetTabFocusMode, toggleComment } = cmdMod
    const { HighlightStyle, bracketMatching, indentUnit, syntaxHighlighting } = langMod
    const { closeBrackets, closeBracketsKeymap } = autoMod
    const { tags } = hlMod

    const theme = EditorView.theme({
      '&': {
        backgroundColor: 'var(--surface)',
        color: 'var(--ink)',
        fontFamily: 'var(--mono)',
        fontSize: '0.875rem',
        minHeight: `${minHeightPx.value}px`,
      },
      '&.cm-focused': { outline: 'none' },
      '.cm-scroller': { fontFamily: 'var(--mono)', lineHeight: '1.6', overflow: 'auto' },
      '.cm-content': { caretColor: 'var(--primary)', padding: '10px 0' },
      '.cm-line': { padding: '0 12px' },
      '.cm-gutters': {
        backgroundColor: 'var(--surface-2)',
        color: 'var(--muted)',
        borderRight: '1px solid var(--rule)',
        userSelect: 'none',
      },
      '.cm-activeLine': { backgroundColor: 'color-mix(in srgb, var(--primary-soft) 55%, transparent)' },
      '.cm-activeLineGutter': { backgroundColor: 'var(--surface-2)', color: 'var(--ink)' },
      '.cm-selectionBackground, &.cm-focused .cm-selectionBackground, ::selection': {
        backgroundColor: 'color-mix(in srgb, var(--primary) 22%, transparent)',
      },
      '.cm-matchingBracket': {
        backgroundColor: 'var(--primary-soft)',
        outline: '1px solid var(--primary-line)',
      },
      '.cm-placeholder': { color: 'var(--muted)', fontStyle: 'italic' },
    })

    const highlight = HighlightStyle.define([
      { tag: [tags.keyword, tags.controlKeyword, tags.operatorKeyword, tags.definitionKeyword, tags.moduleKeyword], color: 'var(--code-kw)' },
      { tag: [tags.string, tags.special(tags.string), tags.character, tags.regexp], color: 'var(--code-str)' },
      { tag: [tags.typeName, tags.className, tags.namespace, tags.macroName], color: 'var(--code-type)' },
      { tag: [tags.number, tags.bool, tags.null, tags.atom], color: 'var(--code-num)' },
      { tag: [tags.comment, tags.lineComment, tags.blockComment, tags.docComment], color: 'var(--code-com)', fontStyle: 'italic' },
      { tag: [tags.function(tags.variableName), tags.function(tags.definition(tags.variableName)), tags.function(tags.propertyName)], color: 'var(--code-fn)', fontWeight: '500' },
    ])

    wrapComp = new Compartment()
    lineWrapExt = EditorView.lineWrapping
    mq = typeof window !== 'undefined' && typeof window.matchMedia === 'function'
      ? window.matchMedia('(pointer: coarse), (max-width: 640px)')
      : null
    mq?.addEventListener?.('change', handleMediaChange)

    const extensions = [
      lineNumbers(),
      theme,
      syntaxHighlighting(highlight),
      EditorState.tabSize.of(langSpec.value?.tabSize ?? 4),
      indentUnit.of(langSpec.value?.indentUnit ?? '    '),
      wrapComp.of(mq?.matches ? lineWrapExt : []),
      ...(loadedLang ? [loadedLang] : []),
      EditorView.contentAttributes.of({
        ...(props.id ? { id: props.id } : {}),
        spellcheck: 'false',
        autocapitalize: 'off',
        autocomplete: 'off',
        autocorrect: 'off',
      }),
    ]

    if (props.readonly) {
      extensions.push(EditorState.readOnly.of(true), EditorView.editable.of(false))
    } else {
      extensions.push(
        highlightActiveLine(),
        highlightActiveLineGutter(),
        bracketMatching(),
        closeBrackets(),
        history(),
        ...(props.placeholder ? [cmPlaceholder(props.placeholder)] : []),
        keymap.of([
          { key: 'Escape', run: temporarilySetTabFocusMode },
          { key: 'Mod-/', run: toggleComment },
          indentWithTab,
          ...closeBracketsKeymap,
          ...defaultKeymap,
          ...historyKeymap,
        ]),
        EditorView.updateListener.of((u) => {
          if (u.docChanged && !applyingExternal) updateValue(u.state.doc.toString())
        }),
      )
    }

    view = new EditorView({
      state: EditorState.create({ doc: props.modelValue, extensions }),
      parent: host.value,
    })
    ready.value = true
  } catch {
    loadFailed.value = true
    plainText.value = true
  }
}

function destroyEditor() {
  mq?.removeEventListener?.('change', handleMediaChange)
  mq = null
  view?.destroy()
  view = null
  wrapComp = null
  lineWrapExt = null
  ready.value = false
}

function togglePlainText() {
  plainText.value = !plainText.value
}

function insertSymbol(insert: string, back = 0) {
  const actual = insert === '\t' ? (langSpec.value?.indentUnit ?? '\t') : insert
  if (view && !plainText.value) {
    const sel = view.state.selection.main
    const pos = sel.from + actual.length - back
    view.dispatch({
      changes: { from: sel.from, to: sel.to, insert: actual },
      selection: { anchor: pos },
    })
    view.focus()
    return
  }
  const el = document.getElementById(props.id ? `${props.id}-plain` : '') as HTMLTextAreaElement | null
  if (el) {
    const start = el.selectionStart ?? props.modelValue.length
    const end = el.selectionEnd ?? start
    const next = props.modelValue.slice(0, start) + actual + props.modelValue.slice(end)
    updateValue(next)
    void nextTick(() => {
      el.focus()
      const caret = start + actual.length - back
      el.setSelectionRange(caret, caret)
    })
    return
  }
  updateValue(props.modelValue + actual)
}

async function resetStarter() {
  if (!showReset.value || props.starterCode == null) return
  const ok = await confirmDialog({
    title: t('exam.codeEditor.resetConfirm'),
    confirmLabel: t('exam.codeEditor.resetStarter'),
    cancelLabel: t('common.cancel'),
  })
  if (!ok) return
  updateValue(props.starterCode)
}

watch(() => props.modelValue, (val) => {
  if (!view || val === view.state.doc.toString()) return
  applyingExternal = true
  view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: val } })
  applyingExternal = false
})

watch(plainText, (isPlain) => {
  if (isPlain) destroyEditor()
  else void nextTick(() => mountEditor())
})

onMounted(() => {
  if (!plainText.value) void mountEditor()
})

onBeforeUnmount(() => {
  disposed = true
  destroyEditor()
})
</script>

<template>
  <div class="code-editor" :class="{ readonly, plain: plainText }">
    <div v-if="showHeader" class="ce-head">
      <div class="ce-meta">
        <span v-if="filename" class="ce-file mono">{{ filename }}</span>
        <span v-if="langLabel" class="ce-lang mono">{{ langLabel }}</span>
      </div>
      <div v-if="!readonly" class="ce-acts">
        <UButton
          v-if="showReset"
          color="neutral"
          variant="ghost"
          size="xs"
          icon="i-lucide-rotate-ccw"
          class="ce-reset"
          @click="resetStarter"
        >
          {{ $t('exam.codeEditor.resetStarter') }}
        </UButton>
        <UButton
          v-if="!loadFailed"
          color="neutral"
          variant="ghost"
          size="xs"
          class="ce-mode"
          @click="togglePlainText"
        >
          {{ plainText ? $t('exam.codeEditor.richEditor') : $t('exam.codeEditor.plainText') }}
        </UButton>
      </div>
    </div>

    <div v-if="!plainText" ref="host" class="ce-cm" :class="{ loading: !ready }" />
    <UTextarea
      v-else
      :id="id ? `${id}-plain` : undefined"
      autoresize
      :rows="readonly ? Math.max(2, modelValue.split('\n').length) : minRows"
      :readonly="readonly"
      spellcheck="false"
      autocapitalize="off"
      autocomplete="off"
      class="w-full ce-plain"
      :model-value="modelValue"
      :placeholder="placeholder"
      @update:model-value="updateValue"
    />

    <div v-if="!readonly" class="ce-symbar" role="toolbar" :aria-label="$t('exam.codeEditor.symbols')">
      <button
        v-for="sym in SYMBOLS"
        :key="sym.key"
        type="button"
        class="ce-sym mono"
        @mousedown.prevent
        @click="insertSymbol(sym.insert, sym.back)"
      >
        {{ sym.label }}
      </button>
    </div>
  </div>
</template>

<style scoped>
.code-editor {
  border: 1px solid var(--rule-strong);
  border-radius: var(--radius);
  background: var(--surface);
  overflow: hidden;
  min-width: 0;
  max-width: 100%;
  margin-bottom: 12px;
}
.code-editor.readonly { border-color: var(--rule); }
.code-editor:focus-within:not(.readonly) {
  border-color: var(--primary);
  box-shadow: 0 0 0 2px color-mix(in srgb, var(--primary) 18%, transparent);
}
.ce-head {
  display: flex; align-items: center; justify-content: space-between; gap: 8px; flex-wrap: wrap;
  padding: 5px 10px; border-bottom: 1px solid var(--rule); background: var(--surface-2);
}
.ce-meta, .ce-acts { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; }
.ce-file {
  padding: 1px 7px; border-radius: var(--radius-s); border: 1px solid var(--rule);
  background: var(--surface); color: var(--ink); font-size: var(--fs-xs); font-weight: 600;
}
.ce-lang { color: var(--muted); font-size: var(--fs-xs); font-weight: 600; }
.ce-cm { min-height: 36px; min-width: 0; overflow-x: auto; }
.ce-plain :deep(textarea) {
  border: 0; border-radius: 0; box-shadow: none; background: var(--surface);
  color: var(--ink); font-family: var(--mono); font-size: 0.875rem; line-height: 1.6;
}
.ce-symbar {
  display: none; align-items: center; gap: 6px; padding: 6px 8px;
  border-top: 1px solid var(--rule); background: var(--surface-2); overflow-x: auto;
}
.ce-sym {
  min-width: 40px; min-height: 34px; padding: 0 10px; border: 1px solid var(--rule-strong);
  border-radius: var(--radius-s); background: var(--surface); color: var(--ink);
  font-size: var(--fs-sm); font-weight: 600; cursor: pointer; flex: none;
}
.ce-sym:active { background: var(--primary-soft); border-color: var(--primary); }
@media (pointer: coarse), (max-width: 640px) {
  .ce-cm :deep(.cm-content),
  .ce-plain :deep(textarea) { font-size: 16px; }
  .ce-symbar { display: flex; }
  .ce-sym { min-width: 44px; min-height: 44px; }
}
@media print {
  .ce-head, .ce-symbar { display: none; }
  .code-editor { border-color: #999; }
}
</style>
