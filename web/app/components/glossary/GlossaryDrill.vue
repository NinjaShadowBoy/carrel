<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { Radio, RadioGroup } from '@ui-sdk/vue/radio'
import CarrelSegmented from '../ui/CarrelSegmented.vue'
import type { Lang, GlossaryTerm } from '../../api/types'
import { buildDrillDeck, availableModes, checkTypedAnswer, type DrillCard, type DrillMode, type DrillStyle } from '../../lib/glossaryDrill'
import { renderInline } from '../../lib/markdown'

const props = defineProps<{ terms: GlossaryTerm[]; course: string; lang: Lang; primary: Lang; langs: Lang[] }>()
const emit = defineEmits<{ close: [] }>()
const { t } = useI18n()

const modes = computed(() => availableModes(props.terms, props.langs))
const mode = ref<DrillMode>(modes.value[0] ?? 'term_def')
const style = ref<DrillStyle>('flashcard')
const modeItems = computed(() => modes.value.map((m) => ({ label: t(`glossary.drill.modes.${m}`), value: m })))
const styleItems = computed(() =>
  (['flashcard', 'mcq'] as const).map((s) => ({ label: t(`glossary.drill.styles.${s}`), value: s })),
)
const modeTab = computed<string | number>({ get: () => mode.value, set: (v) => (mode.value = v as DrillMode) })
const styleTab = computed<string | number>({ get: () => style.value, set: (v) => (style.value = v as DrillStyle) })

const deck = ref<DrillCard[]>([])
const round = ref<DrillCard[]>([])
const requeued = ref<DrillCard[]>([])
const index = ref(0)
const done = ref(0)
const firstTryOk = ref(0)
const missed = ref<string[]>([])
const seen = ref<string[]>([])
const streak = ref(0)
let roundNo = 0

const revealed = ref(false)
const typed = ref('')
const typedResult = ref<'correct' | 'incorrect' | null>(null)
const selected = ref<number | null>(null)
const mcqResult = ref<'correct' | 'incorrect' | null>(null)

const total = computed(() => round.value.length + requeued.value.length)
const finished = computed(() => total.value > 0 && index.value >= total.value)
const card = computed(() => round.value[index.value] ?? requeued.value[index.value - round.value.length] ?? null)
const isTyping = computed(() => mode.value === 'cloze' && style.value === 'flashcard')

function resetCard() {
  revealed.value = false
  typed.value = ''
  typedResult.value = null
  selected.value = null
  mcqResult.value = null
}

function startRound(ids?: string[]) {
  roundNo++
  deck.value = buildDrillDeck(props.terms, {
    mode: mode.value,
    lang: props.lang,
    primary: props.primary,
    langs: props.langs,
    seed: (Date.now() + roundNo * 7919) >>> 0,
  })
  const wanted = ids?.length ? new Set(ids) : null
  round.value = wanted ? deck.value.filter((c) => wanted.has(c.id)) : deck.value
  requeued.value = []
  index.value = 0
  done.value = 0
  firstTryOk.value = 0
  missed.value = []
  seen.value = []
  streak.value = 0
  resetCard()
}

function settle(ok: boolean, again: boolean) {
  const c = card.value
  if (!c) return
  if (!seen.value.includes(c.id)) {
    seen.value.push(c.id)
    if (ok) firstTryOk.value++
    else missed.value.push(c.id)
  }
  streak.value = ok ? streak.value + 1 : 0
  if (again) requeued.value.push(c)
  done.value++
  index.value++
  resetCard()
}

function reveal() {
  revealed.value = true
}
function gotIt() {
  settle(true, false)
}
function again() {
  settle(false, true)
}
function checkTyped() {
  if (!card.value) return
  typedResult.value = checkTypedAnswer(typed.value, card.value.answer) ? 'correct' : 'incorrect'
  revealed.value = true
}
function nextCard() {
  settle(style.value === 'mcq' ? mcqResult.value === 'correct' : typedResult.value === 'correct', false)
}
function pick(i: number) {
  const c = card.value
  if (!c || selected.value !== null || i < 0 || i >= (c.options?.length ?? 0)) return
  selected.value = i
  mcqResult.value = i === c.correctIndex ? 'correct' : 'incorrect'
}
function letter(i: number) {
  return String.fromCharCode(65 + i)
}
function optClass(i: number, c: DrillCard) {
  return {
    right: selected.value !== null && i === c.correctIndex,
    wrong: selected.value === i && i !== c.correctIndex,
    picked: selected.value === i,
  }
}
function retryMissed() {
  startRound([...missed.value])
}
function onEnterInput() {
  if (!revealed.value) checkTyped()
  else nextCard()
}

function onSpace() {
  if (finished.value || !card.value) return
  if (style.value === 'mcq') {
    if (mcqResult.value) nextCard()
    return
  }
  if (!revealed.value) reveal()
  else if (isTyping.value) nextCard()
  else gotIt()
}
function onKeydown(e: KeyboardEvent) {
  const el = e.target as HTMLElement | null
  const tag = el?.tagName
  if (tag === 'INPUT' || tag === 'TEXTAREA' || el?.isContentEditable) return
  if (tag === 'BUTTON') {
    if (style.value === 'mcq' && /^[1-4]$/.test(e.key)) pick(Number(e.key) - 1)
    return
  }
  if (e.key === ' ' || e.code === 'Space') {
    e.preventDefault()
    onSpace()
  } else if (style.value === 'mcq' && /^[1-4]$/.test(e.key) && !finished.value) {
    pick(Number(e.key) - 1)
  } else if (e.key === 'Enter' && style.value === 'mcq' && mcqResult.value && !finished.value) {
    e.preventDefault()
    nextCard()
  }
}

/** Escaped blanks render as literal underscores instead of markdown emphasis. */
function inline(s: string) {
  return renderInline(s.replace(/_{5}/g, '\\_\\_\\_\\_\\_'), props.course)
}

watch([mode, style], () => startRound())
onMounted(() => {
  startRound()
  window.addEventListener('keydown', onKeydown)
})
onBeforeUnmount(() => window.removeEventListener('keydown', onKeydown))
</script>

<template>
  <section class="gd" :aria-label="$t('glossary.drill.title')">
    <header class="gd-top">
      <div class="gd-heading">
        <h2>{{ $t('glossary.drill.title') }}</h2>
      </div>
      <UButton icon="i-lucide-arrow-left" variant="soft" size="sm" @click="emit('close')">
        {{ $t('glossary.drill.back') }}
      </UButton>
    </header>

    <p v-if="props.terms.length < 2" class="gd-empty">{{ $t('glossary.drill.needMore') }}</p>

    <template v-else>
      <div class="gd-controls">
        <fieldset class="gd-field gd-mode-field">
          <legend class="gd-label">{{ $t('glossary.drill.modeLabel') }}</legend>
          <div class="gd-tab-scroll">
            <CarrelSegmented
              :model-value="String(modeTab)"
              :items="modeItems"
              size="xs"
              :aria-label="$t('glossary.drill.modeLabel')"
              @update:model-value="modeTab = $event"
            />
          </div>
        </fieldset>
        <fieldset v-if="deck.length >= 2" class="gd-field">
          <legend class="gd-label">{{ $t('glossary.drill.styleLabel') }}</legend>
          <CarrelSegmented
            :model-value="String(styleTab)"
            :items="styleItems"
            size="xs"
            :aria-label="$t('glossary.drill.styleLabel')"
            @update:model-value="styleTab = $event"
          />
        </fieldset>
      </div>

      <div class="gd-progress">
        <UProgress
          :model-value="done"
          :max="total"
          size="sm"
          class="gd-bar"
          :aria-label="$t('glossary.drill.progress', { done, total })"
        />
        <span class="small muted num">{{ $t('glossary.drill.progress', { done, total }) }}</span>
        <UBadge v-if="streak > 0" color="success" variant="soft" size="sm">
          {{ $t('glossary.drill.streak', { n: streak }) }}
        </UBadge>
      </div>

      <Transition name="fade" mode="out-in">
      <div v-if="finished" key="done" class="gd-done">
        <h3>{{ $t('glossary.drill.doneTitle') }}</h3>
        <p>{{ $t('glossary.drill.doneScore', { ok: firstTryOk, total: round.length }) }}</p>
        <div class="gd-actions">
          <UButton
            v-if="missed.length"
            color="primary"
            variant="solid"
            icon="i-lucide-rotate-ccw"
            @click="retryMissed"
          >
            {{ $t('glossary.drill.retryMissed', { n: missed.length }) }}
          </UButton>
          <UButton variant="soft" icon="i-lucide-shuffle" @click="startRound()">
            {{ $t('glossary.drill.restart') }}
          </UButton>
          <UButton variant="ghost" @click="emit('close')">{{ $t('glossary.drill.back') }}</UButton>
        </div>
      </div>

      <article v-else-if="card" :key="`${card.id}-${index}`" class="gd-card">
        <div class="gd-meta">
          <UBadge color="primary" variant="soft" size="sm">{{ $t(`glossary.drill.modes.${card.mode}`) }}</UBadge>
          <span v-if="card.promptLang" class="gd-lang">{{ $t(`lang.${card.promptLang}`) }}</span>
        </div>
        <div class="gd-prompt" :lang="card.promptLang" v-html="inline(card.prompt)"></div>

        <div v-if="style === 'mcq'" class="gd-mcq">
          <RadioGroup
            :value="selected !== null ? String(selected) : null"
            :read-only="selected !== null"
            :aria-label="$t('glossary.drill.title')"
            class="gd-options"
            @value-change="(v) => v !== null && pick(Number(v))"
          >
            <Radio v-for="(opt, i) in card.options ?? []" :key="i" :value="String(i)">
              <template #render="{ props: radioProps }">
                <button
                  v-bind="radioProps"
                  type="button"
                  class="gd-opt"
                  :class="optClass(i, card)"
                >
                  <span class="gd-key">{{ letter(i) }}</span>
                  <span v-html="inline(opt)"></span>
                </button>
              </template>
            </Radio>
          </RadioGroup>
          <div v-if="selected !== null" class="gd-feedback" :class="mcqResult">
            <strong>{{ mcqResult === 'correct' ? $t('glossary.drill.correct') : $t('glossary.drill.incorrect') }}</strong>
            <span
              v-if="mcqResult !== 'correct' && card.correctIndex !== undefined && card.options?.[card.correctIndex]"
              v-html="inline(card.options[card.correctIndex]!)"
            ></span>
          </div>
          <div v-if="selected !== null" class="gd-after">
            <div v-if="card.extra" class="gd-extra" v-html="inline(card.extra)"></div>
            <p v-if="card.source" class="gd-src">{{ card.source }}</p>
          </div>
          <UButton v-if="selected !== null" color="primary" variant="solid" @click="nextCard">
            {{ $t('glossary.drill.next') }}
          </UButton>
        </div>

        <div v-else class="gd-flash">
          <div v-if="isTyping" class="gd-type">
            <label class="sr-only" for="gd-answer">{{ $t('glossary.drill.typeAnswer') }}</label>
            <UInput
              id="gd-answer"
              v-model="typed"
              class="gd-input"
              :placeholder="$t('glossary.drill.typeAnswer')"
              autocomplete="off"
              :readonly="revealed"
              @keydown.enter.prevent="onEnterInput"
            />
          </div>

          <div v-if="!revealed" class="gd-actions">
            <UButton v-if="isTyping" color="primary" variant="solid" icon="i-lucide-check" @click="checkTyped">
              {{ $t('glossary.drill.check') }}
            </UButton>
            <UButton variant="soft" @click="reveal">{{ $t('glossary.drill.reveal') }}</UButton>
          </div>

          <div v-else class="gd-after">
            <div v-if="typedResult" class="gd-feedback" :class="typedResult">
              <strong>{{ typedResult === 'correct' ? $t('glossary.drill.correct') : $t('glossary.drill.incorrect') }}</strong>
              <span v-if="typedResult === 'incorrect'" v-html="inline($t('glossary.drill.expected'))"></span>
              <span v-if="typedResult === 'incorrect'" v-html="inline(card.answer)"></span>
            </div>
            <div class="gd-answer" :lang="card.answerLang" v-html="inline(card.answer)"></div>
            <div v-if="card.extra" class="gd-extra" v-html="inline(card.extra)"></div>
            <p v-if="card.source" class="gd-src">{{ card.source }}</p>
            <div class="gd-actions">
              <UButton v-if="typedResult" color="primary" variant="solid" @click="nextCard">
                {{ $t('glossary.drill.next') }}
              </UButton>
              <template v-else>
                <UButton color="primary" variant="solid" icon="i-lucide-check" @click="gotIt">
                  {{ $t('glossary.drill.knewIt') }}
                </UButton>
                <UButton variant="soft" icon="i-lucide-rotate-ccw" @click="again">
                  {{ $t('glossary.drill.again') }}
                </UButton>
              </template>
            </div>
          </div>
        </div>

        <p class="gd-hint small muted">{{ $t('glossary.drill.keyHint') }}</p>
      </article>
      </Transition>
    </template>
  </section>
</template>

<style scoped>
.gd { display: flex; flex-direction: column; gap: 14px; }
.gd-top { display: flex; align-items: center; justify-content: space-between; gap: 12px; flex-wrap: wrap; }
.gd-heading { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; }
.gd-heading h2 { margin: 0; font-size: var(--fs-h2); font-weight: 600; }
.gd-empty { margin: 0; padding: 24px; text-align: center; color: var(--muted); border: 1px dashed var(--rule); border-radius: var(--radius-l); }
.gd-controls { display: flex; gap: 18px; flex-wrap: wrap; align-items: flex-end; }
.gd-field { min-width: 0; max-width: 100%; margin: 0; padding: 0; border: 0; }
.gd-tab-scroll { overflow-x: auto; max-width: 100%; scrollbar-width: thin; -webkit-overflow-scrolling: touch; }
.gd-label { padding: 0 0 5px; font-size: var(--fs-sm); font-weight: 600; color: var(--muted); }
.gd-progress { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; }
.gd-bar { flex: 1; min-width: min(100%, 120px); }
.gd-card, .gd-done { border: 1px solid var(--rule); border-radius: 12px; background: var(--surface); box-shadow: var(--shadow-s); }
.gd-card { display: flex; flex-direction: column; gap: 16px; padding: 24px; }
.gd-meta { display: flex; align-items: center; gap: 10px; }
.gd-lang { font-size: var(--fs-xs); color: var(--muted); text-transform: uppercase; letter-spacing: 0.06em; }
.gd-prompt { font: 400 var(--fs-read)/var(--lh-read) var(--serif); }
.gd-prompt :deep(p) { margin: 0; }
.gd-answer { border-top: 1px solid var(--rule); padding-top: 14px; font: 400 var(--fs-read)/var(--lh-read) var(--serif); color: var(--ink); }
.gd-answer :deep(p), .gd-extra :deep(p), .gd-feedback :deep(p) { margin: 0; }
.gd-after { display: flex; flex-direction: column; gap: 10px; align-items: flex-start; }
.gd-extra { color: var(--ink-2); font-size: var(--fs-ui); }
.gd-src { margin: 0; padding: 2px 6px; border-radius: var(--radius-s); background: var(--surface-2); color: var(--muted); font: 11px var(--mono); }
.gd-actions { display: flex; gap: 8px; flex-wrap: wrap; }
.gd-options { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 220px), 1fr)); gap: 8px; }
.gd-opt { display: flex; align-items: flex-start; gap: 10px; width: 100%; height: auto; min-height: 40px; padding: 10px 12px; border: 1px solid var(--rule); border-radius: var(--radius); background: var(--surface-2); color: var(--ink); text-align: left; font: 400 var(--fs-ui)/1.5 var(--sans); cursor: pointer; transition: border-color var(--t-fast), background var(--t-fast); }
.gd-opt:hover:not(:disabled):not([data-readonly]) { border-color: var(--primary); background: var(--primary-soft); }
.gd-opt:disabled, .gd-opt[data-readonly] { cursor: default; }
.gd-opt :deep(p) { margin: 0; }
.gd-opt.right { border-color: var(--ok); background: var(--ok-soft); }
.gd-opt.wrong { border-color: var(--bad); background: var(--bad-soft); }
.gd-key { flex: none; display: inline-grid; place-items: center; width: 22px; height: 22px; border: 1px solid var(--rule); border-radius: var(--radius-s); background: var(--surface); color: var(--muted); font: 600 12px/1 var(--sans); }
.gd-feedback { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; padding: 9px 12px; border-radius: var(--radius); font-size: var(--fs-sm); }
.gd-feedback.correct { color: var(--ok); background: var(--ok-soft); }
.gd-feedback.incorrect { color: var(--bad); background: var(--bad-soft); }
.gd-type { display: flex; min-width: 0; }
.gd-input { flex: 1; min-width: 0; }
.gd-hint { margin: 0; }
.gd-done { display: flex; flex-direction: column; align-items: center; gap: 12px; padding: 28px; text-align: center; }
.gd-done h3 { margin: 0; font-size: var(--fs-h2); }
.gd-done p { margin: 0; color: var(--muted); }
@media (max-width: 640px) {
  .gd-card { gap: 12px; padding: 16px; }
  .gd-options { grid-template-columns: 1fr; }
  .gd-actions > * { flex: 1 1 120px; }
  .gd-field { width: 100%; }
}
@media (pointer: coarse) {
  .gd-opt, .gd-actions :deep(button) { min-height: 44px; }
}
</style>
