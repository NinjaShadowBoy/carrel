<script setup lang="ts">
// Paper mode (port of v1 paperView): printable subject, clock, Finish.
// Scans are uploaded on the review screen once the paper exam is finished.
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import ExamTimer from '~/components/exam/ExamTimer.vue'
import DiagramFigure from '~/components/lesson/DiagramFigure.vue'
import QuestionText from '../QuestionText.vue'
import Tx from '~/components/Tx.vue'
import { api } from '~/api/client'
import type { Attempt, Question } from '~/api/types'
import { txProps } from '~/components/exam/common'
import { confirmDialog } from '~/stores/confirm'
import { useCourse } from '~/stores/course'
import { reportError } from '~/stores/toasts'

const props = defineProps<{ attempt: Attempt }>()
const emit = defineEmits<{ update: [a: Attempt] }>()
const { t } = useI18n()
const ctx = useCourse()
const busy = ref(false)
const print = () => window.print()
const tp = computed(() => txProps(props.attempt.lang))
const title = computed(() => ctx.course.value?.title || ctx.course.value?.short || '')
const code = computed(() => ctx.course.value?.short || '')
const totalPoints = computed(() => props.attempt.items.reduce((sum, it) => sum + it.points, 0))

// What the paper must leave room for. '' = the answer is marked on the
// options themselves (circle one), so no answer area is printed.
const kind = (q: Question) => {
  if (['mcq', 'pick_false', 'multi'].includes(q.format)) return q.has_text ? 'area' : ''
  if (q.format === 'justify_options') return 'area tall'
  if (q.format === 'code_trace') return 'trace'
  if (q.format === 'code_write') return 'code'
  if (q.format === 'parsons') return 'parsons'
  if (q.format === 'order') return 'order'
  if (q.format === 'label_diagram') return 'labels'
  if (q.format === 'hotspot') return 'region'
  return ['open', 'exercise'].includes(q.format) ? 'area tall' : 'area'
}

async function finish() {
  if (!(await confirmDialog({ title: t('exam.confirmFinishPaper'), confirmLabel: t('exam.finish') }))) return
  busy.value = true
  try {
    emit('update', await api.submitAttempt(ctx.id.value, props.attempt.id, { items: [] }))
  } catch (e) {
    reportError(e)
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <div class="paper">
    <ExamTimer :started="attempt.started!" :limit-min="attempt.limit_min" />
    <UAlert color="info" icon="i-lucide-info" class="noprint my-3.5" :description="$t('exam.paperHelp')" :ui="{ actions: 'w-full flex-wrap' }">
      <template #actions>
        <UButton icon="i-lucide-printer" @click="print">{{ $t('exam.print') }}</UButton>
        <span class="spacer"></span>
        <UButton color="primary" variant="solid" :loading="busy" @click="finish">{{ $t('exam.finish') }}</UButton>
      </template>
    </UAlert>

    <article class="sheet subject">
      <header class="subject-head">
        <p class="kicker">{{ $t('exam.paperKicker') }}</p>
        <h1 class="title">{{ title }}</h1>
        <p v-if="code && code !== title" class="code mono">{{ code }}</p>
        <p class="meta">
          <span>{{ $t('exam.paperHead', { n: attempt.items.length, min: attempt.limit_min }) }}</span>
          <span class="sep" aria-hidden="true">·</span>
          <span>{{ $t('exam.points', totalPoints) }}</span>
          <span class="sep" aria-hidden="true">·</span>
          <span>{{ $t('exam.attemptId') }} <span class="mono">{{ attempt.id }}</span></span>
        </p>
        <p class="name">
          <span>{{ $t('exam.name') }}</span>
          <span class="fill"></span>
        </p>
      </header>

      <section v-for="it in attempt.items" :key="it.n" class="q" :aria-labelledby="`q-${it.n}`">
        <header class="qhead">
          <h2 :id="`q-${it.n}`" class="qno">Q{{ it.n }}</h2>
          <p class="qmeta">
            <span class="qformat">{{ $t(`exam.format.${it.q.format}`) }}</span>
            <span class="qpts">{{ $t('exam.points', it.points) }}</span>
          </p>
        </header>

        <DiagramFigure
          v-if="it.q.diagram"
          :diagram-ref="it.q.diagram"
          :course="ctx.id.value"
          :lang="attempt.lang === 'both' ? undefined : attempt.lang"
          exam-mode
          :paper-mode="it.q.format === 'hotspot'"
          :hotspot-targets="it.q.format === 'hotspot' ? it.q.targets : undefined"
          class="qdiagram"
        />
        <div class="prompt"><QuestionText :t="it.q.prompt" v-bind="tp" /></div>

        <pre v-if="it.q.format === 'code_trace' && it.q.code" class="snippet">{{ it.q.code }}</pre>
        <div v-else-if="it.q.format === 'code_write' && (it.q.starter_code || it.q.filename || it.q.language)" class="paper-code-head">
          <p v-if="it.q.filename || it.q.language" class="code-meta mono">{{ [it.q.filename, it.q.language].filter(Boolean).join(' · ') }}</p>
          <pre v-if="it.q.starter_code" class="snippet">{{ it.q.starter_code }}</pre>
        </div>

        <ol v-if="it.q.options?.length" type="A" class="popts" :class="{ 'code-opts': it.q.format === 'parsons' }">
          <li v-for="(o, i) in it.q.options" :key="i">
            <Tx literal v-if="it.q.format === 'parsons'" :t="o" v-bind="tp" />
            <QuestionText v-else :t="o" v-bind="tp" /><span v-if="it.q.format === 'justify_options'" class="tf">[T] [F]</span>
          </li>
        </ol>

        <div v-if="kind(it.q)" class="answer">
          <span class="answer-label">{{ $t('exam.answer') }}</span>
          <p v-if="kind(it.q) === 'order'" class="hint">{{ $t('exam.orderLine') }} <span class="mono">____ ____ ____ ____ ____</span></p>
          <p v-else-if="kind(it.q) === 'labels'" class="hint">
            {{ $t('exam.labelLine') }}
            <span v-for="(_, pi) in it.q.diagram?.mask ?? []" :key="pi" class="mr-3">{{ pi + 1 }}: ____</span>
          </p>
          <p v-else-if="kind(it.q) === 'region'" class="hint">{{ $t('exam.hotspotLine') }} ____</p>
          <template v-else-if="kind(it.q) === 'trace'">
            <p class="hint">{{ $t('exam.codeOutputLine') }}</p>
            <div class="answer-area short"></div>
          </template>
          <p v-else-if="kind(it.q) === 'parsons'" class="hint">
            {{ $t('exam.parsons.paperLine') }}
            <span class="blanks"><span v-for="(_, li) in it.q.options ?? []" :key="li">____</span></span>
          </p>
          <div v-else class="answer-area" :class="kind(it.q)"></div>
        </div>

        <footer class="confidence">
          <span class="conf-label">{{ $t('exam.confidenceBoxes') }}</span>
          <span class="conf-chips" aria-hidden="true"><span>S</span><span>U</span><span>G</span></span>
          <span class="conf-legend">{{ $t('exam.confidenceLegend') }}</span>
        </footer>
      </section>
    </article>
  </div>
</template>

<style scoped>
.paper { min-width: 0; }
.subject { max-width: 920px; margin: 18px auto 0; padding: clamp(20px, 4vw, 40px) clamp(16px, 4vw, 44px); }
.subject-head { padding-bottom: 16px; border-bottom: 2px solid var(--ink); }
.kicker { margin: 0; font: 600 0.72rem/1 var(--sans); letter-spacing: 0.14em; text-transform: uppercase; color: var(--muted); }
.title { margin: 6px 0 0; font: 500 clamp(1.5rem, 1.2rem + 1.4vw, 2.05rem)/1.15 var(--serif); letter-spacing: -0.01em; }
.code { display: inline-block; margin: 8px 0 0; padding: 2px 9px; border: 1px solid var(--rule-strong); border-radius: 999px; font-size: 0.78rem; color: var(--muted); }
.meta { display: flex; flex-wrap: wrap; gap: 4px 8px; align-items: baseline; margin: 14px 0 0; font-size: var(--fs-sm); color: var(--muted); }
.sep { color: var(--rule-strong); }
.name { display: flex; align-items: baseline; gap: 10px; margin: 16px 0 0; font-size: var(--fs-sm); color: var(--muted); }
.fill { flex: 1; min-height: 1.1em; border-bottom: 1px solid var(--rule-strong); }
.q { padding: 26px 0; border-bottom: 1px solid var(--rule); break-inside: avoid; }
.q:last-child { border-bottom: 0; padding-bottom: 4px; }
.qhead { display: flex; flex-wrap: wrap; align-items: baseline; justify-content: space-between; gap: 4px 12px; margin-bottom: 4px; }
.qno { margin: 0; font: 700 1.15rem/1.2 var(--sans); letter-spacing: 0.01em; }
.qmeta { display: flex; align-items: baseline; gap: 10px; margin: 0; font-size: var(--fs-sm); color: var(--muted); }
.qpts { padding: 1px 9px; border: 1px solid var(--rule-strong); border-radius: 999px; font-weight: 600; color: var(--ink); white-space: nowrap; }
.qdiagram { margin: 10px 0; }
.prompt { margin: 10px 0 12px; font: 400 1.06rem/1.6 var(--serif); white-space: pre-wrap; }
.popts { margin: 8px 0 12px; padding-left: 1.7em; font: 400 1rem/1.55 var(--serif); }
.popts li { padding-left: 0.15em; margin: 2px 0; }
.popts li::marker { font: 700 0.92em var(--sans); }
.tf { margin-left: 10px; font: 600 0.8rem var(--mono); color: var(--muted); }
.snippet {
  margin: 8px 0; padding: 10px 12px; border: 1px solid var(--rule); border-radius: 4px;
  background: var(--surface-2); color: var(--ink); font: 400 0.875rem/1.55 var(--mono);
  white-space: pre-wrap; overflow-wrap: anywhere;
}
.code-opts { font-family: var(--mono); font-size: 0.875rem; }
.paper-code-head { margin: 8px 0; }
.code-meta { margin: 0 0 6px; font-size: 0.78rem; color: var(--muted); }
.answer { margin-top: 12px; }
.answer-label { display: block; margin-bottom: 6px; font: 600 0.72rem/1 var(--sans); letter-spacing: 0.1em; text-transform: uppercase; color: var(--muted); }
.hint { margin: 6px 0; font-size: var(--fs-sm); color: var(--muted); }
.blanks { display: inline-flex; flex-wrap: wrap; gap: 0 14px; font-family: var(--mono); }
.answer-area {
  min-height: 120px; border: 1px solid var(--rule-strong); border-radius: 6px;
  background-image: repeating-linear-gradient(to bottom, transparent 0, transparent 31px, var(--rule) 31px, var(--rule) 32px);
}
.answer-area.tall { min-height: 260px; }
.answer-area.short { min-height: 72px; }
.answer-area.code { min-height: 280px; font-family: var(--mono); }
.confidence { display: flex; align-items: center; flex-wrap: wrap; gap: 8px; margin-top: 10px; font-size: var(--fs-sm); color: var(--muted); }
.conf-label { font-weight: 600; }
.conf-chips { display: inline-flex; gap: 6px; }
.conf-chips span {
  display: inline-flex; align-items: center; justify-content: center; width: 22px; height: 22px;
  border: 1px solid var(--rule-strong); border-radius: 4px; font: 600 12px var(--sans); color: var(--ink);
}
.conf-legend { font-style: italic; }
@media (max-width: 560px) {
  .subject { padding: 16px 14px; }
  .title { font-size: 1.45rem; }
  .answer-area.tall { min-height: 200px; }
}
@page { size: A4; margin: 16mm 14mm; }
@media print {
  .subject { max-width: none; margin: 0; padding: 0; border: 0; border-radius: 0; box-shadow: none; }
  .subject-head { border-color: #000; break-after: avoid; }
  .q { border-color: #bbb; }
  .qhead { break-after: avoid; }
  .title, .qno, .prompt, .popts { color: #000; }
  .kicker, .meta, .qmeta, .hint, .answer-label, .confidence, .code, .name { color: #444; }
  .code, .qpts, .conf-chips span { border-color: #999; }
  .prompt, .popts { color: #000; }
  .snippet { background: none; border-color: #999; color: #000; }
  .answer-area { border-color: #999; background-image: repeating-linear-gradient(to bottom, transparent 0, transparent 31px, #ccc 31px, #ccc 32px); }
}
</style>
