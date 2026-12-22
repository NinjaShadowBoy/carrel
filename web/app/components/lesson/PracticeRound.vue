<script setup lang="ts">
import { computed, nextTick, ref, shallowRef } from 'vue'
import type { Lang, QuizBlock, QuizProgress } from '~/api/types'
// #slice rewards
import { useUiStore } from '~/stores/ui'
import { app } from '~/stores/app'
import { cue } from '~/lib/rewards/audio'
import ButlerFigure from '../ui/ButlerFigure.vue'
import SoundMenu from '../rewards/SoundMenu.vue'
import DailyGoal from '../rewards/DailyGoal.vue'
// #end rewards
import QuizBlockView from './QuizBlockView.vue'
import { practiceQuestions, type QuizCtx } from './quiz'

const props = defineProps<{
  course: string
  title: string
  lang: Lang
  questions: QuizBlock[]
  ctx: QuizCtx
}>()
// #slice rewards
const ui = useUiStore()
const showButler = computed(() => app.info?.settings.show_butler ?? ui.mascotEnabled)
// #end rewards
const limit = 5
const available = computed(() => practiceQuestions(props.questions, props.ctx.progress))
const open = ref(false)
const queue = shallowRef<QuizBlock[]>([])
const rest = shallowRef<QuizBlock[]>([])
const index = ref(0)
const answers = ref<Record<string, QuizProgress>>(Object.create(null))
const current = computed(() => queue.value[index.value])
const result = computed(() => current.value && answers.value[current.value.id])
const missed = computed(() => queue.value.filter(q => answers.value[q.id]?.correct === false))
const stage = ref<HTMLElement>()
const question = ref<InstanceType<typeof QuizBlockView>>()
const actions = ref<HTMLElement>()

// Snapshot the order on entry. Saved answers inform selection but never reveal
// the key before a new attempt. The normal lesson save path remains authoritative.
const session: QuizCtx = {
  get progress() { return answers.value },
  save(id, answer, correct) {
    if (result.value || current.value?.id !== id) return
    answers.value[id] = { answer, correct, at: new Date().toISOString() }
    props.ctx.save(id, answer, correct)
    void nextTick(() => {
      actions.value?.querySelector('button')?.focus({ preventScroll: true })
      const explanation = stage.value?.querySelector<HTMLElement>('.explain')
      if (explanation && explanation.offsetHeight > window.innerHeight * .6) {
        explanation.scrollIntoView({ block: 'start' })
      } else {
        actions.value?.scrollIntoView({ block: 'nearest' })
      }
    })
  },
}

function begin(batch: QuizBlock[], retry = false) {
  if (!retry) rest.value = batch.slice(limit)
  queue.value = batch.slice(0, limit)
  answers.value = Object.create(null)
  index.value = 0
  open.value = true
  focusQuestion()
}
function focusQuestion() {
  void nextTick(() => {
    stage.value?.focus({ preventScroll: true })
    stage.value?.closest('[role="dialog"]')?.scrollTo(0, 0)
  })
}
function advance() {
  if (!result.value) return
  index.value++
  // #slice rewards
  if (!current.value) cue('complete')
  // #end rewards
  focusQuestion()
}
</script>

<template>
  <div v-if="available.length" class="practice-entry noprint">
    <UButton class="begin-round" size="md" color="primary" variant="solid" trailing-icon="i-lucide-arrow-right" @click="begin(available)">
      {{ $t('round.start') }}
    </UButton>
    <span>{{ $t('round.count', Math.min(available.length, limit)) }}</span>
    <UModal v-model:open="open" fullscreen :title="$t('round.name')" :description="title"
      :ui="{ content: 'overflow-y-auto overscroll-contain bg-(--bg) rounded-none' }">
      <template #content>
        <div class="practice">
          <div class="practice-head">
            <UIcon name="i-lucide-book-open" class="size-5 shrink-0 text-primary" aria-hidden="true" />
            <span class="practice-title" :title="title">{{ title }}</span>
            <!-- #slice rewards -->
            <SoundMenu />
            <!-- #end rewards -->
            <UButton variant="ghost" color="neutral" class="exit" icon="i-lucide-x" :aria-label="$t('common.close')" @click="open = false" />
          </div>
          <div class="track" role="progressbar" :aria-label="$t('round.name')" :aria-valuemax="queue.length"
            :aria-valuenow="Object.keys(answers).length">
            <span v-for="(q, i) in queue" :key="q.id" :class="{ active: index === i, hit: answers[q.id]?.correct, miss: answers[q.id]?.correct === false }" />
          </div>
          <div class="round-body">
            <Transition name="round-step">
              <div v-if="current" :key="current.id" ref="stage" class="stage" @keydown="question?.onOptionKey($event)" tabindex="-1" role="group"
                :aria-label="$t('round.step', { n: index + 1, total: queue.length })">
                <div class="step">
                  <span>{{ $t('round.step', { n: index + 1, total: queue.length }) }}</span>
                  <span>{{ $t(`quiz.format.${current.format}`) }}</span>
                </div>
                <QuizBlockView ref="question" round :quiz="current" :ctx="session" :course="course" :lang="lang">
                  <!-- #slice rewards -->
                  <template v-if="showButler" #companion>
                    <ButlerFigure :size="108" :mood="result ? (result.correct ? 'success' : 'retry') : 'thinking'" />
                  </template>
                  <!-- #end rewards -->
                </QuizBlockView>
                <div v-if="result" ref="actions" class="round-actions">
                  <UButton color="primary" variant="solid" size="lg" trailing-icon="i-lucide-arrow-right" @click="advance">
                    {{ $t(index + 1 === queue.length ? 'round.finish' : 'round.next') }}
                  </UButton>
                </div>
              </div>
              <div v-else ref="stage" class="recap" tabindex="-1" role="status">
                <!-- #slice rewards -->
                <div v-if="showButler" class="study-window">
                  <ButlerFigure :size="146" mood="complete" />
                </div>
                <!-- #end rewards -->
                <h2>{{ $t('round.complete') }}</h2>
                <p>{{ $t('round.score', { right: queue.length - missed.length, total: queue.length }) }}</p>
                <!-- #slice rewards -->
                <DailyGoal class="recap-goal" />
                <!-- #end rewards -->
                <div class="round-actions">
                  <UButton v-if="missed.length" color="primary" variant="solid" size="lg" icon="i-lucide-rotate-ccw" @click="begin(missed, true)">
                    {{ $t('round.retry', missed.length) }}
                  </UButton>
                  <UButton v-if="rest.length" color="primary" :variant="missed.length ? 'outline' : 'solid'" size="lg" trailing-icon="i-lucide-arrow-right" @click="begin(rest)">
                    {{ $t('round.another') }}
                  </UButton>
                  <UButton size="lg" color="primary" :variant="missed.length || rest.length ? 'ghost' : 'solid'" @click="open = false">
                    {{ $t('round.back') }}
                  </UButton>
                </div>
              </div>
            </Transition>
          </div>
        </div>
      </template>
    </UModal>
  </div>
</template>

<style scoped>
.practice-entry { display: flex; align-items: center; flex-wrap: wrap; gap: 12px; margin-top: 20px; font: 500 var(--fs-sm) var(--sans); color: var(--muted); }
.begin-round { min-height: 42px; padding-inline: 18px; }
.practice { width: min(100%, 760px); margin-inline: auto; color: var(--ink); padding: max(26px, env(safe-area-inset-top)) clamp(18px, 4vw, 36px) max(40px, env(safe-area-inset-bottom)); font-family: var(--sans); }
.practice-head, .step { display: flex; justify-content: space-between; align-items: center; gap: 14px; }
.practice-head { margin: 0 0 14px; gap: 10px; }
.exit { min-height: 44px; min-width: 44px; justify-content: center; }
.practice-title { flex: 1; font-weight: 600; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.track { display: flex; gap: 6px; }
.track span { position: relative; flex: 1; background: var(--surface-3); height: 8px; border-radius: 6px; overflow: hidden; }
.track span::before { content: ''; position: absolute; inset: 0; background: var(--primary); transform: scaleX(0); transform-origin: left; }
.track .active::before { transform: scaleX(.16); }
.track .hit::before { background: var(--ok); transform: scaleX(1); }
.track .miss::before { background: var(--warn); transform: scaleX(1); }
.round-body { position: relative; }
.stage, .recap { outline: none; }
.step { margin: clamp(28px, 7vh, 84px) 0 12px; font: 550 var(--fs-sm)/1.4 var(--sans); color: var(--muted); font-variant-numeric: tabular-nums; }
.step span:first-child { color: var(--primary); font-weight: 650; }
.step span:last-child { text-align: right; }
.round-actions { display: flex; justify-content: flex-end; gap: 12px; flex-wrap: wrap; margin-top: 22px; scroll-margin-bottom: 20px; }
.round-actions button { min-height: 44px; padding-inline: 22px; white-space: normal; justify-content: center; }
.recap { padding: clamp(24px, 9vh, 110px) 0 12px; display: grid; justify-items: center; text-align: center; }
/* #slice rewards */
.recap .study-window { width: clamp(158px, 29vh, 256px); }
.recap { container: overview / inline-size; }
.recap-goal { margin-top: 20px; width: 100%; }
/* #end rewards */
.recap h2 { font: 650 clamp(1.75rem, 4vw, 2.55rem)/1.16 var(--serif); margin: 20px 0 8px; letter-spacing: -.025em; }
.recap p { color: var(--ink-2); font: 500 1rem/1.5 var(--sans); margin: 0; }
.recap .round-actions { margin-top: 30px; justify-content: center; }
@media (max-width: 540px) {
  .practice { padding-block: max(12px, env(safe-area-inset-top)) max(24px, env(safe-area-inset-bottom)); }
  .step { margin: 24px 0 12px; }
  /* #slice rewards */
  .stage .butler { width: 64px; height: 64px; }
  /* #end rewards */
  .round-actions, .round-actions button { width: 100%; }
  .begin-round { min-height: 44px; }
}
@media (prefers-reduced-motion: no-preference) {
  .track span::before { transition: transform 320ms var(--ease-out-quint), background-color 140ms; }
  .round-step-enter-active, .round-step-leave-active { transition: opacity 150ms ease, transform 170ms var(--ease-out-quint); }
  .round-step-leave-active { position: absolute; inset: 0 0 auto; pointer-events: none; }
  .round-step-enter-from { opacity: 0; transform: translateX(12px); }
  .round-step-leave-to { opacity: 0; transform: translateX(-12px); }
}

</style>
