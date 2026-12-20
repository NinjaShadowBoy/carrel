<script setup lang="ts">
// Answer inputs per format (port of v1 renderInputs). Mutates `answer` in place
// and emits `change` so the runner can save the draft.
import { computed, onBeforeUnmount, onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { Toggle, ToggleGroup } from '@ui-sdk/vue/toggle'
import Tx from '../Tx.vue'
import CarrelSegmented from '../ui/CarrelSegmented.vue'
import CodeEditor from './CodeEditor.vue'
import ExecResultsPanel from './ExecResultsPanel.vue'
import { api, ApiError } from '../../api/client'
import type { AttemptLang, ExecResult, ItemAnswer, ParsonsLine, Question } from '../../api/types'
import { useAppStore } from '../../stores/app'
import { LETTERS, txProps } from './common'

const props = defineProps<{
  q: Question
  answer: ItemAnswer
  lang?: AttemptLang
  n: number
  courseId?: string
  attemptId?: string
}>()
const emit = defineEmits<{ change: [] }>()
const { t } = useI18n()
const appStore = useAppStore()
const opts = computed(() => props.q.options ?? [])
const tp = computed(() => txProps(props.lang))
const name = computed(() => `q${props.n}`)

function setChoice(v: ItemAnswer['choice']) {
  props.answer.choice = v
  emit('change')
}

const codeLines = computed(() => (props.q.code ?? '').split('\n'))
const codeChoice = computed<string>({
  get: () => (typeof props.answer.choice === 'string' ? props.answer.choice : ''),
  set: (v) => setChoice(v),
})

/** Normalize either Parsons storage shape into one internal view. */
const placed = computed<ParsonsLine[]>(() => {
  const c = props.answer.choice
  if (!Array.isArray(c)) return []
  const out: ParsonsLine[] = []
  for (const e of c) {
    if (typeof e === 'number') out.push({ line: e, indent: 0 })
    else if (e && typeof e === 'object' && typeof (e as ParsonsLine).line === 'number') {
      const p = e as ParsonsLine
      out.push({ line: p.line, indent: props.q.indent ? (p.indent ?? 0) : 0 })
    }
  }
  return out
})
const available = computed(() =>
  opts.value.map((_, i) => i).filter((i) => !placed.value.some((e) => e.line === i)),
)
function setPlaced(list: ParsonsLine[]) {
  setChoice(props.q.indent ? list.map((e) => ({ line: e.line, indent: e.indent })) : list.map((e) => e.line))
}
function addLine(line: number) {
  setPlaced([...placed.value, { line, indent: 0 }])
}
function removeLine(pos: number) {
  setPlaced(placed.value.filter((_, i) => i !== pos))
}
function moveLine(pos: number, d: number) {
  const next = [...placed.value]
  const tgt = pos + d
  if (tgt < 0 || tgt >= next.length) return
  ;[next[pos], next[tgt]] = [next[tgt], next[pos]]
  setPlaced(next)
}
function indentLine(pos: number, d: number) {
  if (!props.q.indent) return
  const next = placed.value.map((e) => ({ ...e }))
  const v = next[pos].indent + d
  if (v < 0 || v > 6) return
  next[pos].indent = v
  setPlaced(next)
}

function toggleMulti(i: number) {
  const cur = new Set(Array.isArray(props.answer.choice) ? (props.answer.choice as number[]) : [])
  if (cur.has(i)) cur.delete(i)
  else cur.add(i)
  setChoice(cur.size ? [...cur].sort((a, b) => a - b) : null)
}
const multiHas = (i: number) => Array.isArray(props.answer.choice) && (props.answer.choice as number[]).includes(i)
const radioItems = computed(() => opts.value.map((_, i) => ({ value: i, label: LETTERS[i] })))
const radioChoice = computed<number | undefined>({
  get: () => (typeof props.answer.choice === 'number' ? props.answer.choice : undefined),
  set: (v) => setChoice(v ?? null),
})
const tf = computed<(boolean | null)[]>(() =>
  Array.isArray(props.answer.choice) ? (props.answer.choice as (boolean | null)[]) : opts.value.map(() => null),
)
const tfItems = computed(() => [
  { label: t('quiz.true'), value: 'true' },
  { label: t('quiz.false'), value: 'false' },
])
// '' selects no tab, so an unanswered row shows neither button pressed
const tfValue = (i: number) => (tf.value[i] === true ? 'true' : tf.value[i] === false ? 'false' : '')
function setTf(i: number, v: boolean) {
  const arr = [...tf.value]
  arr[i] = v
  setChoice(arr)
}
const order = computed<number[]>(() =>
  Array.isArray(props.answer.choice) && props.answer.choice.length === opts.value.length
    ? (props.answer.choice as number[])
    : opts.value.map((_, i) => i),
)
function move(pos: number, d: number) {
  const o = [...order.value]
  const tgt = pos + d
  if (tgt < 0 || tgt >= o.length) return
  ;[o[pos], o[tgt]] = [o[tgt], o[pos]]
  setChoice(o)
}
const maskPins = computed(() => props.q.diagram?.mask ?? [])
const labelMatches = computed<(number | null)[]>(() => {
  const len = maskPins.value.length
  if (Array.isArray(props.answer.choice) && props.answer.choice.length === len) {
    return props.answer.choice as (number | null)[]
  }
  return Array.from({ length: len }, () => null)
})
function setLabelMatch(pinIdx: number, raw: string) {
  const arr = [...labelMatches.value]
  arr[pinIdx] = raw === '' ? null : Number(raw)
  setChoice(arr as number[])
}
const hotspotTargets = computed(() => props.q.targets ?? [])
const hotspotSelected = computed(() =>
  typeof props.answer.choice === 'string' && props.answer.choice ? props.answer.choice : null,
)
const placeholder = computed(() =>
  props.q.format === 'justify_options'
    ? t('exam.ph.justifyEach')
    : ['pick_false', 'mcq', 'multi'].includes(props.q.format)
      ? t('exam.ph.justify')
      : t('exam.ph.answer'),
)
const isCodeWrite = computed(() => props.q.format === 'code_write')
const useCodeEditorForText = computed(
  () => !!props.q.has_text && !!props.q.language && ['open', 'exercise', 'spot_error'].includes(props.q.format),
)
// Pre-seed starter_code once when a code_write item starts empty.
// isAnswered() rejects unmodified starter_code so this never falsely marks it done.
if (isCodeWrite.value && props.q.starter_code && (props.answer.text == null || props.answer.text === '')) {
  props.answer.text = props.q.starter_code
}
function onText(v: string) {
  props.answer.text = v
  emit('change')
}

const canRunSampleTests = computed(
  () =>
    isCodeWrite.value &&
    !!props.q.env &&
    !!props.courseId &&
    !!props.attemptId &&
    !appStore.onDevice &&
    !!appStore.info?.settings?.practical_runner_enabled &&
    !!appStore.info?.tools?.sandbox?.available,
)
const runningSample = ref(false)
const execResult = ref<ExecResult | null>(null)
const runError = ref<{ unavailable: boolean; message: string } | null>(null)

async function runSampleTests() {
  if (!canRunSampleTests.value || runningSample.value) return
  runningSample.value = true
  runError.value = null
  try {
    const res = await api.runExamCode(props.courseId!, props.attemptId!, props.n, props.answer.text ?? '')
    execResult.value = res
  } catch (e) {
    execResult.value = null
    if (e instanceof ApiError && (e.status === 503 || e.code === 'SANDBOX_UNAVAILABLE')) {
      runError.value = { unavailable: true, message: t('exam.sandbox.unavailableHint') }
    } else {
      runError.value = {
        unavailable: false,
        message: e instanceof Error && e.message ? e.message : t('exam.sandbox.runFailed'),
      }
    }
  } finally {
    runningSample.value = false
  }
}

function isEditableTarget(el: EventTarget | null): boolean {
  const node = el as HTMLElement | null
  if (!node) return false
  if (node.isContentEditable) return true
  if (node.closest?.('.cm-editor, input, textarea, select, [contenteditable="true"]')) return true
  return false
}

function onShortcutKey(e: KeyboardEvent) {
  if (e.metaKey || e.ctrlKey || e.altKey) return
  if (isEditableTarget(e.target)) return
  if (document.querySelector('[role="dialog"]')) return

  const key = e.key
  let idx = -1
  if (/^[1-9]$/.test(key)) {
    idx = Number(key) - 1
  } else if (/^[a-iA-I]$/.test(key)) {
    idx = key.toLowerCase().charCodeAt(0) - 97
  }
  if (idx < 0) return

  const fmt = props.q.format
  if ((fmt === 'mcq' || fmt === 'pick_false') && idx < opts.value.length) {
    e.preventDefault()
    setChoice(idx)
  } else if (fmt === 'multi' && idx < opts.value.length) {
    e.preventDefault()
    toggleMulti(idx)
  } else if (fmt === 'hotspot' && idx < hotspotTargets.value.length) {
    e.preventDefault()
    const target = hotspotTargets.value[idx]!
    setChoice(hotspotSelected.value === target ? null : target)
  }
}

onMounted(() => window.addEventListener('keydown', onShortcutKey))
onBeforeUnmount(() => window.removeEventListener('keydown', onShortcutKey))
</script>

<template>
  <div class="inputs">
    <URadioGroup
      v-if="q.format === 'mcq' || q.format === 'pick_false'"
      v-model="radioChoice"
      :name="name"
      variant="card"
      :items="radioItems"
      :ui="{ root: 'w-full', fieldset: 'w-full grid grid-cols-1 gap-2.5', item: 'w-full min-w-0 items-start cursor-pointer transition-colors hover:border-primary/40 has-[[data-state=checked]]:border-primary has-[[data-state=checked]]:bg-primary/5', wrapper: 'w-full min-w-0', label: 'w-full min-w-0 cursor-pointer' }"
      class="choice-list mb-3.5"
    >
      <template #label="{ item }">
        <span class="opt-label">
          <kbd class="l">{{ item.label }}</kbd>
          <span class="o"><Tx :t="opts[item.value]" v-bind="tp" /></span>
        </span>
      </template>
    </URadioGroup>

    <ul v-else-if="q.format === 'multi'" class="opts">
      <li v-for="(o, i) in opts" :key="i">
        <UCheckbox
          class="opt"
          :class="{ sel: multiHas(i) }"
          :ui="{ root: 'w-full items-start', wrapper: 'w-full min-w-0', label: 'w-full min-w-0 cursor-pointer flex items-start gap-3' }"
          :model-value="multiHas(i)"
          @update:model-value="toggleMulti(i)"
        >
          <template #label>
            <kbd class="l">{{ LETTERS[i] }}</kbd>
            <span class="o"><Tx :t="o" v-bind="tp" /></span>
          </template>
        </UCheckbox>
      </li>
    </ul>

    <ul v-else-if="q.format === 'justify_options'" class="opts">
      <li v-for="(o, i) in opts" :key="i" class="tf">
        <kbd class="l">{{ LETTERS[i] }}</kbd>
        <span class="o"><Tx :t="o" v-bind="tp" /></span>
        <CarrelSegmented
          :model-value="tfValue(i)"
          :items="tfItems"
          size="xs"
          class="tf-choices"
          :aria-label="`${LETTERS[i]}`"
          @update:model-value="(v) => setTf(i, v === 'true')"
        />
      </li>
    </ul>

    <ol v-else-if="q.format === 'order'" class="opts order">
      <li v-for="(oi, pos) in order" :key="oi">
        <span class="mvs">
          <UButton color="neutral" variant="ghost" square size="xs" icon="i-lucide-chevron-up" :disabled="pos === 0" :aria-label="$t('exam.moveUp')" @click="move(pos, -1)" />
          <UButton color="neutral" variant="ghost" square size="xs" icon="i-lucide-chevron-down" :disabled="pos === order.length - 1" :aria-label="$t('exam.moveDown')" @click="move(pos, 1)" />
        </span>
        <span class="opt static"><span class="l">{{ pos + 1 }}</span><span class="o"><Tx :t="opts[oi]" v-bind="tp" /></span></span>
      </li>
    </ol>

    <div v-else-if="q.format === 'label_diagram'" class="label-diag">
      <ol v-if="opts.length" type="A" class="word-bank">
        <li v-for="(o, i) in opts" :key="i">
          <span class="l">{{ LETTERS[i] }}</span>
          <span class="o"><Tx :t="o" v-bind="tp" /></span>
        </li>
      </ol>
      <div class="pin-grid">
        <label v-for="(_, pinIdx) in maskPins" :key="pinIdx" class="pin-row">
          <span class="pin-badge">{{ pinIdx + 1 }}</span>
          <select
            class="pin-select"
            :aria-label="$t('exam.pin', { n: pinIdx + 1 })"
            :value="labelMatches[pinIdx] ?? ''"
            @change="setLabelMatch(pinIdx, ($event.target as HTMLSelectElement).value)"
          >
            <option value="">—</option>
            <option v-for="(_, oi) in opts" :key="oi" :value="oi">{{ LETTERS[oi] }}</option>
          </select>
        </label>
      </div>
    </div>

    <div v-else-if="q.format === 'hotspot'" class="hotspot-input">
      <p class="hotspot-hint">{{ $t('exam.hotspotHint') }}</p>
      <div v-if="hotspotSelected" class="hotspot-sel">
        <span class="hotspot-sel-lbl">{{ $t('exam.hotspotSelected') }}:</span>
        <span class="hotspot-sel-val mono">{{ hotspotSelected }}</span>
        <UButton size="xs" color="neutral" variant="ghost" @click="setChoice(null)">{{ $t('exam.clearSelection') }}</UButton>
      </div>
      <ToggleGroup
        v-if="hotspotTargets.length"
        :value="hotspotSelected ? [hotspotSelected] : []"
        :aria-label="$t('exam.hotspotHint')"
        class="hotspot-pills"
        @value-change="(vals) => setChoice(vals[0] ?? null)"
      >
        <Toggle
          v-for="(tid, i) in hotspotTargets"
          :key="tid"
          :value="tid"
          class="hotspot-pill"
          :class="{ sel: hotspotSelected === tid }"
        >
          <kbd class="l">{{ LETTERS[i] ?? String(i + 1) }}</kbd>
          <span class="mono">{{ tid }}</span>
        </Toggle>
      </ToggleGroup>
    </div>

    <div v-else-if="q.format === 'code_trace'" class="code-trace">
      <div class="code-panel">
        <div v-if="q.language" class="code-lang">{{ q.language }}</div>
        <div class="code-lines">
          <span v-for="(line, li) in codeLines" :key="li" class="code-line">{{ line || ' ' }}</span>
        </div>
      </div>
      <label class="out-label" :for="`out-${n}`">{{ $t('exam.codeOutput') }}</label>
      <UTextarea
        :id="`out-${n}`"
        v-model="codeChoice"
        autoresize
        :rows="3"
        spellcheck="false"
        autocapitalize="off"
        autocomplete="off"
        class="w-full code-input"
        :placeholder="$t('exam.ph.codeOutput')"
      />
    </div>

    <div v-else-if="q.format === 'parsons'" class="parsons">
      <p class="p-label">{{ $t('exam.parsons.solution') }}</p>
      <p v-if="!placed.length" class="p-empty">{{ $t('exam.parsons.emptySolution') }}</p>
      <ol v-else class="p-list">
        <li
          v-for="(entry, pos) in placed"
          :key="`${entry.line}-${pos}`"
          class="p-line"
          :style="{ paddingLeft: `${q.indent ? entry.indent * 20 : 0}px` }"
        >
          <span class="p-n num">{{ pos + 1 }}</span>
          <code class="p-code"><Tx :t="opts[entry.line]" v-bind="tp" /></code>
          <span class="p-acts">
            <UButton color="neutral" variant="ghost" square size="xs" icon="i-lucide-chevron-up" :disabled="pos === 0" :aria-label="$t('exam.moveUp')" @click="moveLine(pos, -1)" />
            <UButton color="neutral" variant="ghost" square size="xs" icon="i-lucide-chevron-down" :disabled="pos === placed.length - 1" :aria-label="$t('exam.moveDown')" @click="moveLine(pos, 1)" />
            <template v-if="q.indent">
              <UButton color="neutral" variant="ghost" square size="xs" icon="i-lucide-indent-decrease" :disabled="entry.indent <= 0" :aria-label="$t('exam.parsons.dedent')" @click="indentLine(pos, -1)" />
              <UButton color="neutral" variant="ghost" square size="xs" icon="i-lucide-indent-increase" :disabled="entry.indent >= 6" :aria-label="$t('exam.parsons.indent')" @click="indentLine(pos, 1)" />
            </template>
            <UButton color="neutral" variant="ghost" square size="xs" icon="i-lucide-x" :aria-label="$t('exam.parsons.removeLine')" @click="removeLine(pos)" />
          </span>
        </li>
      </ol>
      <p class="p-label p-pool-label">{{ $t('exam.parsons.pool') }}</p>
      <p v-if="!available.length" class="p-empty">{{ $t('exam.parsons.poolDone') }}</p>
      <div v-else class="p-pool">
        <button
          v-for="oi in available"
          :key="oi"
          type="button"
          class="p-pool-line"
          :aria-label="$t('exam.parsons.addLine')"
          @click="addLine(oi)"
        >
          <UIcon name="i-lucide-plus" class="p-plus" />
          <code class="p-code"><Tx :t="opts[oi]" v-bind="tp" /></code>
        </button>
      </div>
      <p class="p-hints">
        <template v-if="q.indent">{{ $t('exam.parsons.indentHint') }} </template>
        {{ $t('exam.parsons.distractorHint') }}
      </p>
    </div>

    <div v-else-if="q.format === 'code_write'" class="code-write">
      <div v-if="q.env || canRunSampleTests" class="code-write-bar">
        <div v-if="q.env" class="code-env mono">{{ $t('exam.codeEditor.env', { env: q.env }) }}</div>
        <UButton
          v-if="canRunSampleTests"
          size="xs"
          color="primary"
          variant="soft"
          icon="i-lucide-play"
          :loading="runningSample"
          @click="runSampleTests"
        >
          {{ runningSample ? $t('exam.sandbox.running') : $t('exam.sandbox.runSampleTests') }}
        </UButton>
      </div>
      <CodeEditor
        :id="`code-${n}`"
        :model-value="answer.text ?? ''"
        :language="q.language"
        :filename="q.filename"
        :starter-code="q.starter_code"
        :min-rows="10"
        :placeholder="$t('exam.ph.codeWrite')"
        @update:model-value="onText"
      />
      <UAlert
        v-if="runError"
        :color="runError.unavailable ? 'warning' : 'error'"
        icon="i-lucide-circle-alert"
        :title="runError.unavailable ? $t('exam.sandbox.unavailable') : $t('exam.sandbox.runFailed')"
        :description="runError.message"
        class="mt-1"
      />
      <ExecResultsPanel
        v-if="execResult"
        :result="execResult"
        :title="$t('exam.sandbox.resultsTitle')"
        :default-open="true"
      />
    </div>

    <template v-if="!isCodeWrite && q.has_text">
      <label class="sr-only" :for="`txt-${n}`">{{ placeholder }}</label>
      <CodeEditor
        v-if="useCodeEditorForText"
        :id="`txt-${n}`"
        :model-value="answer.text ?? ''"
        :language="q.language"
        :filename="q.filename"
        :starter-code="q.starter_code"
        :min-rows="q.format === 'open' || q.format === 'exercise' ? 10 : 6"
        :placeholder="placeholder"
        @update:model-value="onText"
      />
      <UTextarea
        v-else
        :id="`txt-${n}`"
        autoresize
        :rows="q.format === 'open' || q.format === 'exercise' ? 10 : 5"
        class="w-full"
        :model-value="answer.text ?? ''"
        :placeholder="placeholder"
        @update:model-value="onText"
      />
    </template>
  </div>
</template>

<style scoped>
/* option text is a paragraph; no bottom margin inside a card */
.inputs { min-width: 0; }
.opt-label :deep(p), .opt :deep(p) { margin: 0; }
.choice-list { width: 100%; }
.choice-list :deep(fieldset) { width: 100%; }
.choice-list :deep(label) { width: 100%; min-width: 0; }
.opts { list-style: none; padding: 0; margin: 0 0 14px; display: grid; gap: 10px; width: 100%; }
.opt {
  display: flex; gap: 12px; align-items: flex-start; width: 100%; padding: 12px 15px;
  border: 1px solid var(--rule); border-radius: 10px; background: var(--surface);
  cursor: pointer; font: 400 1.02rem/1.5 var(--sans);
  transition: border-color var(--t-fast) var(--ease), background-color var(--t-fast) var(--ease);
}
.opt:hover { border-color: var(--primary-line); background: color-mix(in srgb, var(--primary-soft) 50%, var(--surface)); }
.opt.sel { border-color: var(--primary); background: var(--primary-soft); }
.opt.static { cursor: default; flex: 1; }
.opt-label { display: flex; gap: 12px; align-items: flex-start; width: 100%; min-width: 0; font: 400 1.02rem/1.5 var(--sans); color: var(--ink); }
.l {
  display: inline-grid; place-items: center;
  min-width: 24px; height: 24px; padding: 0 6px; margin-top: 1px; flex: none;
  border-radius: 6px; border: 1px solid var(--rule-strong); background: var(--surface-2);
  font: 600 12px/1 var(--sans); color: var(--muted); box-shadow: 0 1px 0 var(--rule);
}
.opt.sel .l,
.choice-list :deep(label:has([data-state="checked"])) .l,
.hotspot-pill.sel .l {
  border-color: var(--primary);
  background: var(--primary);
  color: var(--primary-ink);
  box-shadow: none;
}
.o { flex: 1; min-width: 0; white-space: pre-wrap; overflow-wrap: break-word; }
.tf { display: flex; gap: 12px; align-items: center; padding: 11px 14px; border: 1px solid var(--rule); border-radius: 10px; background: var(--surface); font: 400 1.02rem/1.5 var(--sans); flex-wrap: wrap; }
.tf-choices { flex: 0 0 auto; }
/* Phone: the statement gets the full width, True/False goes under it. */
@media (max-width: 640px) {
  .tf .o { flex-basis: calc(100% - 26px); }
  .tf > :last-child { margin-left: 26px; }
}
.order li { display: flex; gap: 8px; align-items: center; }
.mvs { display: flex; flex-direction: column; }
.label-diag { display: grid; gap: 12px; margin-bottom: 14px; }
.word-bank { list-style: none; padding: 10px 12px; margin: 0; border: 1px solid var(--rule); border-radius: var(--radius); background: var(--surface-2); display: grid; gap: 6px; }
.word-bank li { display: flex; gap: 10px; align-items: baseline; font: 400 1rem/1.45 var(--serif); }
.pin-grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(min(100%, 120px), 1fr)); gap: 8px; }
.pin-row { display: flex; align-items: center; gap: 8px; padding: 6px 10px; border: 1px solid var(--rule-strong); border-radius: var(--radius); background: var(--surface); }
.pin-badge { display: inline-grid; place-items: center; width: 22px; height: 22px; border-radius: 999px; background: var(--primary); color: var(--primary-ink); font: 700 var(--fs-xs) var(--sans); flex: none; }
.pin-select { flex: 1; min-width: 0; border: 0; background: transparent; color: var(--ink); font: 600 var(--fs-sm) var(--sans); cursor: pointer; }
.hotspot-input { display: grid; gap: 10px; margin-bottom: 14px; }
.hotspot-hint { margin: 0; font: 400 var(--fs-sm)/1.45 var(--sans); color: var(--muted); }
.hotspot-sel {
  display: inline-flex; align-items: center; gap: 8px; flex-wrap: wrap;
  padding: 6px 10px; border: 1px solid var(--primary); border-radius: var(--radius);
  background: var(--primary-soft); color: var(--ink); font: 500 var(--fs-sm) var(--sans);
  justify-self: start;
}
.hotspot-sel-lbl { color: var(--muted); }
.hotspot-sel-val { font-weight: 600; }
.hotspot-pills { display: flex; flex-wrap: wrap; gap: 6px; }
.hotspot-pill {
  display: inline-flex; align-items: center; gap: 6px; padding: 5px 10px;
  border: 1px solid var(--rule-strong); border-radius: var(--radius);
  background: var(--surface); color: var(--ink); font: 500 var(--fs-sm) var(--sans);
  cursor: pointer;
}
.hotspot-pill:hover { border-color: var(--primary-line); }
.hotspot-pill.sel { border-color: var(--primary); background: var(--primary-soft); color: var(--primary); }
.code-trace { display: grid; gap: 8px; margin-bottom: 14px; }
.code-panel { border: 1px solid var(--rule); border-radius: var(--radius); background: var(--surface-2); overflow-x: auto; }
.code-lang { padding: 4px 10px; border-bottom: 1px solid var(--rule); color: var(--muted); font: 600 var(--fs-xs) var(--mono); }
.code-lines { counter-reset: codeline; padding: 10px 12px; min-width: max-content; }
.code-line { counter-increment: codeline; display: block; white-space: pre; font: 400 .875rem/1.6 var(--mono); color: var(--ink); }
.code-line::before { content: counter(codeline); display: inline-block; width: 2.25em; margin-right: 10px; text-align: right; color: var(--muted); user-select: none; }
.out-label { font: 600 var(--fs-sm) var(--sans); color: var(--muted); }
.code-input :deep(textarea) { font-family: var(--mono); font-size: .875rem; }
.code-write { display: grid; gap: 6px; margin-bottom: 14px; }
.code-write-bar { display: flex; align-items: center; justify-content: space-between; gap: 8px; flex-wrap: wrap; }
.code-env { justify-self: start; padding: 2px 8px; border-radius: var(--radius-s); border: 1px solid var(--rule); background: var(--surface-2); color: var(--muted); font-size: var(--fs-xs); }
.parsons { display: grid; gap: 8px; margin-bottom: 14px; min-width: 0; }
.p-label { margin: 0; font: 600 var(--fs-sm) var(--sans); color: var(--muted); }
.p-empty { margin: 0; padding: 10px 12px; border: 1px dashed var(--rule-strong); border-radius: var(--radius); background: var(--surface-2); color: var(--muted); font: 400 var(--fs-sm)/1.5 var(--sans); }
.p-list { list-style: none; margin: 0; padding: 0; display: grid; gap: 6px; }
.p-line { display: flex; align-items: flex-start; gap: 8px; padding: 6px 8px; border: 1px solid var(--rule-strong); border-radius: var(--radius); background: var(--surface); }
.p-n { flex: none; min-width: 18px; padding-top: 2px; color: var(--muted); font: 600 var(--fs-xs) var(--mono); }
.p-code { flex: 1; min-width: 0; white-space: pre; overflow-x: auto; scrollbar-width: thin; font: 400 .875rem/1.6 var(--mono); color: var(--ink); }
.p-acts { flex: none; display: flex; flex-wrap: wrap; justify-content: flex-end; gap: 2px; max-width: 168px; }
.p-pool { display: grid; gap: 6px; }
.p-pool-line { display: flex; align-items: center; gap: 10px; width: 100%; min-height: 36px; padding: 6px 10px; border: 1px solid var(--rule-strong); border-radius: var(--radius); background: var(--surface); color: var(--ink); text-align: left; cursor: pointer; }
.p-pool-line:hover { border-color: var(--primary-line); }
.p-plus { flex: none; color: var(--primary); }
.p-hints { margin: 0; color: var(--muted); font: 400 var(--fs-xs)/1.5 var(--sans); }
@media (pointer: coarse), (max-width: 640px) {
  .p-line { flex-wrap: wrap; padding: 8px; }
  .p-line .p-code { flex: 1 1 calc(100% - 28px); }
  .p-acts { flex: 1 0 100%; max-width: none; justify-content: flex-end; padding-top: 6px; border-top: 1px dashed var(--rule); gap: 4px; }
  .p-acts :deep(button) { min-width: 44px; min-height: 44px; }
  .mvs :deep(button) { min-width: 44px; min-height: 44px; }
  .p-pool-line { min-height: 44px; }
}
</style>
