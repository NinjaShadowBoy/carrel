<script setup lang="ts">
// Inline retrieval practice (```quiz blocks). Instant feedback for closed
// formats; reveal + self-rating for short answers.
import { computed, ref } from 'vue'
import { Radio, RadioGroup } from '@ui-sdk/vue/radio'
import type { QuizBlock } from '../../api/types'
import ChallengeInput from './ChallengeInput.vue'
import QuestionText from '../QuestionText.vue'
import { isCorrect, type QuizCtx } from './quiz'

const props = defineProps<{ quiz: QuizBlock; ctx: QuizCtx | null; course: string; round?: boolean }>()
const LETTERS = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ'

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

function answer(a: unknown) {
  retrying.value = false
  props.ctx?.save(props.quiz.id, a, isCorrect(props.quiz, a))
}
// Letter keys work only inside a focused round. Keep native controls and
// modified shortcuts (including assistive technology commands) untouched.
function onOptionKey(e: KeyboardEvent) {
  if (!props.round || answered.value || e.repeat || e.isComposing || e.ctrlKey || e.metaKey || e.altKey || e.shiftKey) return
  const i = LETTERS.indexOf(e.key.toUpperCase())
  if (e.key.length !== 1 || i < 0 || i >= (props.quiz.options?.length ?? 0)) return
  if (props.quiz.format === 'mcq') chooseMcq(String(i))
  else if (props.quiz.format === 'multi') toggleMulti(i)
  else return
  e.preventDefault()
}
defineExpose({ onOptionKey })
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
  asked.value = false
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
  <section class="quiz no-anchor" :class="{ round, answered, ok: correct === true, ko: correct === false }" :aria-labelledby="uid">
    <header v-if="!round" class="qh">
      <span class="q-kind">
        <UIcon name="i-lucide-circle-check-big" class="size-3.5 text-primary" aria-hidden="true" />
        <span>{{ $t(`quiz.format.${quiz.format}`) }}</span>
      </span>
      <UBadge v-if="answered && correct !== null" :color="correct ? 'success' : 'error'">
        {{ correct ? $t('quiz.correct') : $t('quiz.incorrect') }}
      </UBadge>
    </header>
    <div class="question">
      <slot name="companion" />
      <div :id="uid" class="prompt"><QuestionText :t="quiz.prompt" /></div>
    </div>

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
          <button v-bind="radioProps" type="button" class="opt" :class="optState(i)" :aria-keyshortcuts="round && !answered ? LETTERS[i] : undefined">
            <span class="l">
              <UIcon v-if="optState(i) === 'right'" name="i-lucide-check" class="size-3.5" aria-hidden="true" />
              <UIcon v-else-if="optState(i) === 'wrong'" name="i-lucide-x" class="size-3.5" aria-hidden="true" />
              <template v-else>{{ LETTERS[i] }}</template>
            </span>
            <span class="o"><QuestionText :t="o" /></span>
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
            :aria-keyshortcuts="round && !answered ? LETTERS[i] : undefined"
            :checked="answered ? isMine(i) : picks.has(i)"
            :disabled="answered"
            @change="toggleMulti(i)"
          />
          <span class="l">{{ LETTERS[i] }}</span>
          <span class="o"><QuestionText :t="o" /></span>
          <UBadge v-if="optState(i) === 'missed'" color="warning" class="shrink-0">{{ $t('quiz.missed') }}</UBadge>
        </label>
      </div>
      <div v-if="!answered" class="row">
        <UButton color="primary" variant="solid" :size="round ? 'lg' : 'xs'" :disabled="!picks.size" @click="checkMulti">{{ $t('quiz.check') }}</UButton>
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

    <ChallengeInput
      v-else-if="['order', 'match', 'estimate'].includes(quiz.format)"
      :key="answered ? 'review' : 'solve'" :quiz="quiz" :answered="answered" :answer="current" @check="answer"
    />

    <!-- short -->
    <template v-else-if="quiz.format === 'short'">
      <template v-if="!answered">
        <label class="sr-only" :for="uid + '-a'">{{ $t('quiz.yourAnswer') }}</label>
        <UTextarea :id="uid + '-a'" v-model="text" :readonly="round && revealed" class="mb-2 w-full" :rows="3" autoresize :placeholder="$t('quiz.shortPlaceholder')" />
        <div class="flex flex-wrap gap-1.5">
          <UButton v-if="!revealed" :disabled="round && !text.trim()" color="primary" variant="solid" :size="round ? 'lg' : 'xs'" @click="revealed = true">{{ $t('quiz.reveal') }}</UButton>
          <UButton v-if="ctx?.askCheck && text.trim()" size="xs" :disabled="asked" @click="askTutor">
            {{ asked ? $t('quiz.askedTutor') : $t('quiz.askTutor') }}
          </UButton>
        </div>
        <div v-if="revealed" class="model">
          <p class="q-sublabel">{{ $t('quiz.modelAnswer') }}</p>
          <QuestionText :t="quiz.model_answer" :course="course" links />
          <p class="rate-q">{{ $t('quiz.selfRate') }}</p>
          <div class="flex flex-wrap gap-1.5">
            <UButton :size="round ? 'lg' : 'xs'" icon="i-lucide-check" @click="rate(true)">{{ $t('quiz.gotIt') }}</UButton>
            <UButton :size="round ? 'lg' : 'xs'" icon="i-lucide-x" @click="rate(false)">{{ $t('quiz.notQuite') }}</UButton>
          </div>
        </div>
      </template>
      <template v-else>
        <p v-if="typeof current === 'string' && current" class="mine">{{ current }}</p>
        <div class="model">
          <p class="q-sublabel">{{ $t('quiz.modelAnswer') }}</p>
          <QuestionText :t="quiz.model_answer" :course="course" links />
        </div>
      </template>
    </template>

    <Transition name="feedback">
      <div v-if="answered && (quiz.explanation || round)" class="explain" role="status">
        <strong v-if="round" class="verdict">
          <UIcon :name="correct ? 'i-lucide-circle-check' : 'i-lucide-rotate-ccw'" class="size-5" />
          {{ $t(correct ? 'quiz.correct' : 'quiz.incorrect') }}
        </strong>
        <p v-if="!round" class="q-sublabel">{{ $t('quiz.why') }}</p>
        <QuestionText :t="quiz.explanation" :course="course" links />
      </div>
    </Transition>
    <div v-if="answered && !round" class="mt-2 flex justify-end">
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
  padding: clamp(14px, 2vw, 22px);
  overflow-wrap: anywhere;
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
.prompt { font: 520 1.15rem/1.48 var(--serif); margin: 12px 0 18px; color: var(--ink); }
.prompt :deep(p) { margin: 0; }
.opts { display: grid; gap: 9px; margin-bottom: 0; }
.opt {
  display: flex; gap: 11px; align-items: flex-start; text-align: left; width: 100%; height: auto;
  padding: 10px 13px; border: 1px solid var(--rule); border-radius: 9px; background: var(--bg);
  cursor: pointer; color: var(--ink); font: 450 .94rem/1.5 var(--sans);
  transition: border-color var(--t-fast) var(--ease), background-color var(--t-fast) var(--ease), transform var(--t-fast) var(--ease);
}
.quiz:not(.answered) .opt:hover:not(:disabled):not([data-readonly]) {
  border-color: var(--primary-line);
  background: var(--primary-soft);
}
.quiz:not(.answered) .opt:active:not(:disabled):not([data-readonly]) { transform: translateY(1px); }
.opt:disabled, .opt[data-readonly] { cursor: default; }
.opts + .row { margin-top: 14px; }
.opt input { width: 16px; height: 16px; margin-top: 3px; accent-color: var(--primary); }
.opt .l {
  display: inline-grid; place-items: center;
  width: 22px; height: 22px; margin-top: 1px; flex: none;
  border-radius: 6px; border: 1px solid var(--rule-strong); background: var(--surface);
  font: 600 12px/1 var(--sans); color: var(--muted);
  transition: background-color var(--t-fast), border-color var(--t-fast), color var(--t-fast);
}
.quiz:not(.answered) .opt:hover:not(:disabled):not([data-readonly]) .l {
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
.quiz.round { background: transparent; border: 0; padding: 0; box-shadow: none; }
.round .question { display: flex; align-items: center; gap: 16px; margin: 0 0 22px; }
.round .prompt { margin: 0; min-width: 0; font: 600 clamp(1.28rem, 3.2vw, 1.72rem)/1.32 var(--serif); letter-spacing: -.015em; overflow-wrap: anywhere; }
.round .opts { gap: 12px; }
.round .opt { min-height: 58px; align-items: center; padding: 13px 16px; border-radius: 12px; background: var(--surface); box-shadow: var(--shadow-xs); }
.round .opt:has(input:checked:not(:disabled)) { border-color: var(--primary); background: var(--primary-soft); }
.round .opt input { margin-top: 0; }
.round.answered .opt { cursor: default; box-shadow: none; }
.round .opt.right { background: var(--ok-soft); }
.round .opt.wrong { background: var(--warn-soft); border-color: var(--warn); }
.round .opt.wrong .l { background: var(--warn); border-color: var(--warn); }
.round .opt .o { font: 500 .97rem/1.5 var(--sans); overflow-wrap: anywhere; }
.round .opt .l { width: 28px; height: 28px; border-radius: 8px; }
.round .opt .shrink-0 { background: none; color: var(--ink-2); font: 550 var(--fs-xs) var(--sans); }
.round .tf-choice { min-height: 54px; font-size: 1rem; }
.round .explain { border: none; background: var(--ok-soft); color: var(--ink); margin-top: 20px; padding: 15px 18px; border-radius: 12px; }
.round.ko .explain { background: var(--warn-soft); }
.verdict { font: 650 var(--fs-ui)/1.45 var(--sans); display: flex; align-items: center; gap: 7px; color: var(--ok); }
.ko .verdict { color: var(--warn); }
.round .explain div:not(:empty) { margin-top: 6px; }
.round .explain :deep(p:last-child) { margin: 0; }
@media (prefers-reduced-motion: no-preference) {
  .feedback-enter-active, .feedback-leave-active { transition: opacity 150ms ease, transform 150ms ease; }
  .feedback-enter-from, .feedback-leave-to { opacity: 0; transform: translateY(6px); }
  .opt.right .l { animation: stamp 310ms var(--ease-out-quint); }
}
@keyframes stamp { 0% { transform: scale(.73); } 55% { transform: scale(1.14); } }
@media (max-width: 540px) {
  .round .question { gap: 8px; }
  .round .opt { padding: 10px; gap: 8px; flex-wrap: wrap; }
  .round .opt .o { flex-basis: 65%; }
  .round .opt .shrink-0 { margin-left: 36px; padding: 0; }
  .quiz.round .opts { gap: 9px; }
}
</style>
