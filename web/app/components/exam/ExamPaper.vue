<script setup lang="ts">
// Paper mode (port of v1 paperView): printable subject, clock, Finish.
// Scans are uploaded on the review screen once the paper exam is finished.
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import ExamTimer from '~/components/exam/ExamTimer.vue'
import DiagramFigure from '~/components/lesson/DiagramFigure.vue'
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

const box = (q: Question) => {
  if (['mcq', 'pick_false', 'multi'].includes(q.format)) return q.has_text ? 'box' : ''
  if (q.format === 'justify_options') return 'box big'
  if (q.format === 'code_trace') return 'code_trace'
  if (q.format === 'code_write') return 'code_write'
  if (q.format === 'parsons') return 'parsons'
  if (q.format === 'order') return 'order'
  if (q.format === 'label_diagram') return 'label_diagram'
  if (q.format === 'hotspot') return 'hotspot'
  return ['open', 'exercise'].includes(q.format) ? 'box big' : 'box'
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
    <UAlert color="info" icon="i-lucide-info" class="noprint my-3.5" :description="$t('exam.paperHelp')" :ui="{ actions: 'w-full' }">
      <template #actions>
        <UButton icon="i-lucide-printer" @click="print">{{ $t('exam.print') }}</UButton>
        <span class="spacer"></span>
        <UButton color="primary" variant="solid" :loading="busy" @click="finish">{{ $t('exam.finish') }}</UButton>
      </template>
    </UAlert>

    <div class="sheet subject">
      <h1>{{ ctx.course.value?.short || ctx.course.value?.title }} · {{ $t('exam.paperHead', { n: attempt.items.length, min: attempt.limit_min }) }}</h1>
      <p class="small">{{ $t('exam.attemptId') }} <span class="mono">{{ attempt.id }}</span>. {{ $t('exam.name') }} ____________________</p>
      <div v-for="it in attempt.items" :key="it.n" class="q">
        <div class="qhead"><b>Q{{ it.n }}</b><span>{{ $t(`exam.format.${it.q.format}`) }} · {{ $t('exam.points', it.points) }}</span></div>
        <DiagramFigure
          v-if="it.q.diagram"
          :diagram-ref="it.q.diagram"
          :course="ctx.id.value"
          :lang="attempt.lang === 'both' ? undefined : attempt.lang"
          exam-mode
          :paper-mode="it.q.format === 'hotspot'"
          :hotspot-targets="it.q.format === 'hotspot' ? it.q.targets : undefined"
          class="my-2"
        />
        <p class="prompt"><Tx :t="it.q.prompt" v-bind="tp" /></p>
        <pre v-if="it.q.format === 'code_trace' && it.q.code" class="snippet">{{ it.q.code }}</pre>
        <div v-else-if="it.q.format === 'code_write' && (it.q.starter_code || it.q.filename || it.q.language)" class="paper-code-head">
          <span v-if="it.q.filename || it.q.language" class="small muted mono">{{ [it.q.filename, it.q.language].filter(Boolean).join(' · ') }}</span>
          <pre v-if="it.q.starter_code" class="snippet">{{ it.q.starter_code }}</pre>
        </div>
        <ol v-if="it.q.options?.length" type="A" class="popts" :class="{ 'code-opts': it.q.format === 'parsons' }">
          <li v-for="(o, i) in it.q.options" :key="i"><Tx :t="o" v-bind="tp" /><span v-if="it.q.format === 'justify_options'">&nbsp; [T] [F]</span></li>
        </ol>
        <p v-if="box(it.q) === 'order'" class="small">{{ $t('exam.orderLine') }} ____ ____ ____ ____ ____</p>
        <p v-else-if="box(it.q) === 'label_diagram'" class="small">
          {{ $t('exam.labelLine') }}
          <span v-for="(_, pi) in it.q.diagram?.mask ?? []" :key="pi" class="mr-3">{{ pi + 1 }}: ____</span>
        </p>
        <p v-else-if="box(it.q) === 'hotspot'" class="small">{{ $t('exam.hotspotLine') }} ____</p>
        <div v-else-if="box(it.q) === 'code_trace'">
          <p class="small">{{ $t('exam.codeOutputLine') }}</p>
          <div class="box small-box"></div>
        </div>
        <p v-else-if="box(it.q) === 'parsons'" class="small">
          {{ $t('exam.parsons.paperLine') }}
          <span class="blanks"><span v-for="(_, li) in it.q.options ?? []" :key="li" class="mr-3">____</span></span>
        </p>
        <div v-else-if="box(it.q) === 'code_write'" class="box big code-box"></div>
        <div v-else-if="box(it.q)" :class="box(it.q)"></div>
        <div class="confbox">{{ $t('exam.confidenceBoxes') }} [S] [U] [G] <span class="muted">({{ $t('exam.confidenceLegend') }})</span></div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.subject { padding: 28px clamp(16px, 5vw, 48px); margin-top: 18px; }
.subject h1 { font-size: 1.6rem; }
.q { break-inside: avoid; border-bottom: 1px solid var(--rule); padding: 16px 0; }
.qhead { display: flex; justify-content: space-between; font-size: var(--fs-sm); color: var(--muted); }
.qhead b { color: var(--ink); }
.prompt { font: 400 1.05rem/1.55 var(--serif); white-space: pre-wrap; margin: 8px 0; }
.popts { font: 400 1rem/1.5 var(--serif); }
.box { border: 1px solid #999; border-radius: 4px; min-height: 120px; margin-top: 8px; }
.box.big { min-height: 260px; }
.snippet { margin: 8px 0; padding: 10px 12px; border: 1px solid var(--rule); border-radius: 4px; background: var(--surface-2); color: var(--ink); font: 400 .875rem/1.55 var(--mono); white-space: pre-wrap; overflow-wrap: anywhere; }
.code-opts { font-family: var(--mono); font-size: .875rem; }
.box.small-box { min-height: 72px; }
.box.code-box { font-family: var(--mono); min-height: 280px; }
.paper-code-head { margin: 8px 0; }
.blanks { font-family: var(--mono); }
.confbox { font-size: var(--fs-sm); margin-top: 8px; }
@media print {
  .subject { border: 0; box-shadow: none; padding: 0; margin: 0; }
  .prompt, .popts { color: #000; }
  .snippet { background: none; border-color: #999; color: #000; }
}
</style>
