<script setup lang="ts">
import { computed, ref } from 'vue'
import type { QuizBlock } from '../../api/types'
import OrderInput from '../exam/OrderInput.vue'
import QuestionText from '../QuestionText.vue'

const props = defineProps<{ quiz: QuizBlock; answer: unknown; answered: boolean }>()
const emit = defineEmits<{ check: [value: number | number[]] }>()
const options = props.quiz.options ?? []
const picks = ref(options.map((_, i) => props.quiz.format === 'order' ? i : -1))
const active = ref(0)
const estimate = ref(Math.round(((props.quiz.min ?? 0) + (props.quiz.max ?? 0)) / 2))
const key = computed(() => Array.isArray(props.quiz.key) ? props.quiz.key : [])
const response = computed(() => Array.isArray(props.answer) ? props.answer : [])

function pair(index: number) {
  const values = picks.value
  const prior = values.indexOf(index)
  if (prior !== -1) values[prior] = values[active.value]
  values[active.value] = index
  const next = values.indexOf(-1)
  active.value = next === -1 ? (active.value + 1) % values.length : next
}
</script>

<template>
  <div class="challenge">
    <template v-if="quiz.format === 'estimate'">
      <div class="scale">
        <span>{{ quiz.min }}</span>
        <strong class="num">{{ answered ? answer : estimate }}</strong>
        <span>{{ quiz.max }}</span>
      </div>
      <USlider v-if="!answered" v-model="estimate" :min="quiz.min" :max="quiz.max" :step="1"
        :aria-label="$t('quiz.yourAnswer')" size="xl" class="my-3" />
      <div v-else class="target">{{ $t('quiz.target') }} · {{ quiz.key }} {{ quiz.tolerance ? '± ' + quiz.tolerance : '' }}</div>
    </template>
    <template v-else-if="answered">
      <div v-for="(k, i) in key" :key="i" class="row" :class="{ miss: response[i] !== k }">
        <span class="index">{{ i + 1 }}</span>
        <div class="min-w-0">
          <QuestionText v-if="quiz.terms" :t="quiz.terms[i]" class="term" />
          <div v-if="response[i] !== k" class="result wrong">
            <UIcon name="i-lucide-x" class="shrink-0" /><span class="sr-only">{{ $t('quiz.yourAnswer') }}</span>
            <QuestionText :t="options[response[i]]" />
          </div>
          <div class="result">
            <UIcon name="i-lucide-check" class="shrink-0" /><span class="sr-only">{{ $t('quiz.expected') }}</span>
            <QuestionText :t="options[k]" />
          </div>
        </div>
      </div>
    </template>
    <OrderInput v-else-if="quiz.format === 'order'" v-model:order="picks" :q="{ options }" />
    <template v-else>
      <p class="hint">{{ $t('quiz.pairHint') }}</p>
      <button v-for="(term, i) in quiz.terms" :key="i" type="button" class="row"
        :aria-pressed="active === i" @click="active = i">
        <span class="index">{{ i + 1 }}</span>
        <QuestionText class="left" :t="term" />
        <UIcon name="i-lucide-arrow-right" class="shrink-0 text-muted" />
        <QuestionText class="right" :t="options[picks[i]] ?? '…'" />
      </button>
      <div class="pool">
        <button v-for="(option, i) in options" :key="i" type="button" class="tile" @click="pair(i)">
          <span v-if="picks.includes(i)" class="index">{{ picks.indexOf(i) + 1 }}</span>
          <QuestionText :t="option" />
        </button>
      </div>
    </template>
    <UButton v-if="!answered" class="check" color="primary" variant="solid" size="md" :disabled="picks.includes(-1)"
      @click="emit('check', quiz.format === 'estimate' ? estimate : [...picks])">{{ $t('quiz.check') }}</UButton>
  </div>
</template>

<style scoped>
.challenge { display: grid; grid-template-columns: minmax(0, 1fr); gap: 8px; font: 500 .94rem/1.45 var(--sans); }
.challenge .hint { margin: 0 0 6px; color: var(--muted); font-size: var(--fs-sm); }
.row, .tile { display: flex; align-items: center; gap: 10px; text-align: left; border: 1px solid var(--rule); border-radius: 10px; background: var(--surface); padding: 10px; }
button.row, .tile { cursor: pointer; transition: background var(--t-fast), border-color var(--t-fast); }
button.row:hover, .tile:hover, .row[aria-pressed=true] { border-color: var(--primary); background: var(--primary-soft); }
.index { flex: none; display: grid; place-items: center; width: 23px; height: 23px; border-radius: 7px; color: var(--muted); background: var(--surface-2); font-size: .82rem; }
.row[aria-pressed=true] .index { background: var(--primary); color: var(--primary-ink); }
.left, .right { flex: 1; }
.right { color: var(--primary); }
.pool { display: flex; flex-wrap: wrap; gap: 6px; margin-block: 6px; }
.tile { max-width: 100%; }
.check { justify-self: start; margin-top: 6px; }
.scale { display: flex; justify-content: space-between; align-items: center; color: var(--muted); }
.scale strong { font: 600 1.65rem var(--mono); color: var(--primary); }
.target { text-align: center; }
.term { margin-bottom: 4px; }
.result { display: flex; align-items: center; gap: 6px; color: var(--ok); }
.miss { border-color: var(--warn); }
.wrong { color: var(--warn); }
</style>
