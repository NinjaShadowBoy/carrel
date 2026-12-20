<script setup lang="ts">
// Inline retrieval practice (```quiz blocks). Instant feedback for closed
// formats; reveal + self-rating for short answers.
import { computed, ref } from 'vue'
import { Radio, RadioGroup } from '@ui-sdk/vue/radio'
import type { QuizBlock } from '../../api/types'
import { renderInline } from '../../lib/markdown'
import { isCorrect, type QuizCtx } from './quiz'

const props = defineProps<{ quiz: QuizBlock; ctx: QuizCtx | null; course: string }>()
const LETTERS = 'ABCDEFGH'

const saved = computed(() => props.ctx?.progress[props.quiz.id] ?? null)
const retrying = ref(false)
const answered = computed(() => !retrying.value && !!saved.value)

// local state
const pick = ref<number | null>(null)
const picks = ref<Set<number>>(new Set())
const text = ref('')
const revealed = ref(false)
const asked = ref(false)

const current = computed<unknown>(() => (answered.value ? saved.value?.answer : null))
const correct = computed(() => (answered.value ? saved.value?.correct ?? null : null))
const uid = `q-${Math.random().toString(36).slice(2, 8)}`

const md = (s?: string) => renderInline(s ?? '', props.course)

function answer(a: unknown) {
  retrying.value = false
  props.ctx?.save(props.quiz.id, a, isCorrect(props.quiz, a))
}
function chooseMcq(v: string | null) {
  if (answered.value || v === null) return
  const i = Number(v)
  if (!Number.isInteger(i)) return
  pick.value = i
  answer(i)
}
function chooseTf(v: string | null) {
  if (answered.value || v === null) return
  answer(v === 'true')
}
const mcqValue = computed(() =>
  answered.value
    ? typeof current.value === 'number'
      ? String(current.value)
      : null
    : pick.value !== null
      ? String(pick.value)
      : null,
)
const tfValue = computed(() =>
  answered.value && typeof current.value === 'boolean' ? String(current.value) : null,
)
function checkMulti() {
  answer([...picks.value].sort((a, b) => a - b))
}
function toggleMulti(i: number) {
  const s = new Set(picks.value)
  if (s.has(i)) s.delete(i)
  else s.add(i)
  picks.value = s
}
function rate(ok: boolean) {
  retrying.value = false
  props.ctx?.save(props.quiz.id, text.value, ok)
}
function retry() {
  retrying.value = true
  pick.value = null
  picks.value = new Set()
  revealed.value = false
}
function askTutor() {
  props.ctx?.askCheck?.(props.quiz, text.value)
  asked.value = true
}

const optState = (i: number) => {
  if (!answered.value) return ''
  const q = props.quiz
  if (q.format === 'mcq') {
    if (i === q.key) return 'right'
    if (i === current.value) return 'wrong'
  }
  if (q.format === 'multi') {
    const key = Array.isArray(q.key) ? (q.key as number[]) : []
    const mine = Array.isArray(current.value) ? (current.value as number[]) : []
    if (key.includes(i)) return mine.includes(i) ? 'right' : 'missed'
    if (mine.includes(i)) return 'wrong'
  }
  return ''
}
const isMine = (i: number) =>
  answered.value && (current.value === i || (Array.isArray(current.value) && (current.value as number[]).includes(i)))
</script>

<template>
  <section class="quiz no-anchor" :class="{ answered, ok: correct === true, ko: correct === false }" :aria-labelledby="uid">
    <header class="qh">
      <span class="q-kind">
        <UIcon name="i-lucide-circle-check-big" class="size-3.5 text-primary" aria-hidden="true" />
        <span>{{ $t(`quiz.format.${quiz.format}`) }}</span>
      </span>
      <UBadge v-if="answered && correct !== null" :color="correct ? 'success' : 'error'">
        {{ correct ? $t('quiz.correct') : $t('quiz.incorrect') }}
      </UBadge>
    </header>
    <div :id="uid" class="prompt" v-html="md(quiz.prompt)"></div>

    <!-- mcq -->
    <RadioGroup
      v-if="quiz.format === 'mcq'"
      :value="mcqValue"
      :read-only="answered"
      :aria-labelledby="uid"
      class="opts"
      @value-change="chooseMcq"
    >
      <Radio v-for="(o, i) in quiz.options ?? []" :key="i" :value="String(i)">
        <template #render="{ props: radioProps }">
          <button v-bind="radioProps" type="button" class="opt" :class="optState(i)">
            <span class="l">
              <UIcon v-if="optState(i) === 'right'" name="i-lucide-check" class="size-3.5" aria-hidden="true" />
              <UIcon v-else-if="optState(i) === 'wrong'" name="i-lucide-x" class="size-3.5" aria-hidden="true" />
              <template v-else>{{ LETTERS[i] }}</template>
            </span>
            <span class="o" v-html="md(o)"></span>
            <UBadge v-if="answered && isMine(i)" class="shrink-0">{{ $t('quiz.yourAnswer') }}</UBadge>
          </button>
        </template>
      </Radio>
    </RadioGroup>

    <!-- multi -->
    <template v-else-if="quiz.format === 'multi'">
      <div class="opts" role="group" :aria-labelledby="uid">
        <label v-for="(o, i) in quiz.options ?? []" :key="i" class="opt" :class="optState(i)">
          <input
            type="checkbox"
            :checked="answered ? isMine(i) : picks.has(i)"
            :disabled="answered"
            @change="toggleMulti(i)"
          />
          <span class="l">{{ LETTERS[i] }}</span>
          <span class="o" v-html="md(o)"></span>
          <UBadge v-if="optState(i) === 'missed'" color="warning" class="shrink-0">{{ $t('quiz.missed') }}</UBadge>
        </label>
      </div>
      <div v-if="!answered" class="row">
        <UButton color="primary" variant="solid" size="xs" :disabled="!picks.size" @click="checkMulti">{{ $t('quiz.check') }}</UButton>
      </div>
    </template>

    <!-- true / false -->
    <RadioGroup
      v-else-if="quiz.format === 'truefalse'"
      :value="tfValue"
      :read-only="answered"
      :aria-labelledby="uid"
      class="tf"
      @value-change="chooseTf"
    >
      <Radio v-for="v in [true, false]" :key="String(v)" :value="String(v)">
        <template #render="{ props: radioProps }">
          <UButton
            v-bind="radioProps"
            :color="answered && v === quiz.key ? 'success' : answered && current === v ? 'error' : 'neutral'"
            :variant="answered && (v === quiz.key || current === v) ? 'soft' : 'outline'"
            class="tf-choice disabled:opacity-100"
          >
            {{ v ? $t('quiz.true') : $t('quiz.false') }}
          </UButton>
        </template>
      </Radio>
    </RadioGroup>

    <!-- short -->
    <template v-else-if="quiz.format === 'short'">
      <template v-if="!answered">
        <label class="sr-only" :for="uid + '-a'">{{ $t('quiz.yourAnswer') }}</label>
        <UTextarea :id="uid + '-a'" v-model="text" class="mb-2 w-full" :rows="3" autoresize :placeholder="$t('quiz.shortPlaceholder')" />
        <div class="flex flex-wrap gap-1.5">
          <UButton v-if="!revealed" color="primary" variant="solid" size="xs" @click="revealed = true">{{ $t('quiz.reveal') }}</UButton>
          <UButton v-if="ctx?.askCheck && text.trim()" size="xs" :disabled="asked" @click="askTutor">
            {{ asked ? $t('quiz.askedTutor') : $t('quiz.askTutor') }}
          </UButton>
        </div>
        <div v-if="revealed" class="model">
          <p class="q-sublabel">{{ $t('quiz.modelAnswer') }}</p>
          <div v-html="md(quiz.model_answer)"></div>
          <p class="rate-q">{{ $t('quiz.selfRate') }}</p>
          <div class="flex flex-wrap gap-1.5">
            <UButton size="xs" icon="i-lucide-check" @click="rate(true)">{{ $t('quiz.gotIt') }}</UButton>
            <UButton size="xs" icon="i-lucide-x" @click="rate(false)">{{ $t('quiz.notQuite') }}</UButton>
          </div>
        </div>
      </template>
      <template v-else>
        <p v-if="typeof current === 'string' && current" class="mine">{{ current }}</p>
        <div class="model">
          <p class="q-sublabel">{{ $t('quiz.modelAnswer') }}</p>
          <div v-html="md(quiz.model_answer)"></div>
        </div>
      </template>
    </template>

    <div v-if="answered && quiz.explanation" class="explain">
      <p class="q-sublabel">{{ $t('quiz.why') }}</p>
      <div v-html="md(quiz.explanation)"></div>
    </div>
    <div v-if="answered" class="mt-2 flex justify-end">
      <UButton size="xs" variant="ghost" icon="i-lucide-rotate-ccw" @click="retry">{{ $t('quiz.again') }}</UButton>
    </div>
  </section>
</template>

<style scoped>
.quiz {
  font-family: var(--sans);
  border: 1px solid var(--rule);
  border-radius: 12px;
  background: var(--surface);
  box-shadow: var(--shadow-xs);
  padding: 16px 20px 18px;
  transition: border-color var(--t) var(--ease), box-shadow var(--t) var(--ease);
}
.quiz.ok { border-color: color-mix(in srgb, var(--ok) 42%, var(--rule)); }
.quiz.ko { border-color: color-mix(in srgb, var(--bad) 42%, var(--rule)); }
.qh { display: flex; justify-content: space-between; align-items: center; gap: 8px; }
.q-kind {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font: 600 var(--fs-xs)/1.3 var(--sans);
  color: var(--muted);
}
.q-sublabel {
  margin: 0 0 5px;
  font: 600 var(--fs-xs)/1.3 var(--sans);
  color: var(--muted);
}
.prompt { font: 400 1.08rem/1.55 var(--serif); margin: 10px 0 14px; color: var(--ink); }
.prompt :deep(p) { margin: 0; }
.opts { display: grid; gap: 7px; margin-bottom: 10px; }
.opt {
  display: flex; gap: 11px; align-items: flex-start; text-align: left; width: 100%; height: auto;
  padding: 10px 13px; border: 1px solid var(--rule); border-radius: 9px; background: var(--bg);
  cursor: pointer; color: var(--ink); font: 400 1rem/1.48 var(--serif);
  transition: border-color var(--t-fast) var(--ease), background-color var(--t-fast) var(--ease), transform var(--t-fast) var(--ease);
}
.opt:hover:not(:disabled):not([data-readonly]) {
  border-color: var(--primary-line);
  background: var(--primary-soft);
}
.opt:active:not(:disabled):not([data-readonly]) { transform: translateY(1px); }
.opt:disabled, .opt[data-readonly] { cursor: default; }
.opt input { margin-top: 4px; accent-color: var(--primary); }
.opt .l {
  display: inline-grid; place-items: center;
  width: 22px; height: 22px; margin-top: 1px; flex: none;
  border-radius: 6px; border: 1px solid var(--rule-strong); background: var(--surface);
  font: 600 12px/1 var(--sans); color: var(--muted);
  transition: background-color var(--t-fast), border-color var(--t-fast), color var(--t-fast);
}
.opt:hover:not(:disabled):not([data-readonly]) .l {
  border-color: var(--primary);
  background: var(--primary);
  color: var(--primary-ink);
}
.opt .o { flex: 1; min-width: 0; }
.opt .o :deep(p) { margin: 0; }
.opt.right { border-color: color-mix(in srgb, var(--ok) 65%, var(--rule)); background: var(--ok-soft); }
.opt.right .l { border-color: var(--ok); background: var(--ok); color: var(--surface); }
.opt.wrong { border-color: color-mix(in srgb, var(--bad) 65%, var(--rule)); background: var(--bad-soft); }
.opt.wrong .l { border-color: var(--bad); background: var(--bad); color: var(--surface); }
.opt.missed { border-color: var(--warn); border-style: dashed; }
.tf { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 8px; margin-bottom: 10px; }
.tf-choice { justify-content: center; min-height: 46px; transition: background-color 150ms ease, border-color 150ms ease, color 150ms ease, box-shadow 150ms ease; }
.tf-choice:focus-visible, .opt:focus-visible { outline: 2px solid var(--primary); outline-offset: 2px; }
.model, .explain { margin-top: 12px; padding-top: 12px; border-top: 1px solid var(--rule); font: 400 1rem/1.52 var(--serif); }
.model :deep(p), .explain :deep(p) { margin: 0 0 .5em; }
.rate-q { font: 500 var(--fs-sm) var(--sans); margin: 10px 0 6px; }
.mine { font: italic 1rem/1.5 var(--serif); background: var(--surface-2); padding: 8px 10px; border-radius: var(--radius-s); white-space: pre-wrap; }
</style>
