<script setup lang="ts">
import InlineText from '~/components/ui/InlineText.vue'
// One reviewed exam item (port of v1 itemReview): verdict, options with key,
// written answer, feedback, marking scheme, model answer and sources, contest.
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import QuestionText from '../QuestionText.vue'
import Tx from '../Tx.vue'
import Disclosure from '../ui/Disclosure.vue'
import DiagramFigure from '../lesson/DiagramFigure.vue'
import CodeEditor from './CodeEditor.vue'
import ExecResultsPanel from './ExecResultsPanel.vue'
import type { AttemptItem, AttemptLang, Lang, ParsonsLine } from '../../api/types'
import { courseFileUrl } from '../../api/client'
import { fmtClock, fmtNumber, fmtPct } from '../../lib/format'
import { tx } from '../../lib/text'
import { useCourseOptional } from '../../stores/course'
import { app } from '../../stores/app'
import { LETTERS, itemDone, itemRatio, txProps } from './common'
import PolishButton from '../ui/PolishButton.vue'

const props = defineProps<{ it: AttemptItem; lang?: AttemptLang; course: string; contestable: boolean }>()
const emit = defineEmits<{ contest: [n: number, note: string] }>()
const { t } = useI18n()
const ctx = useCourseOptional()
const tp = computed(() => txProps(props.lang))
const primaryLang = computed<Lang>(() => ctx?.primary.value ?? app.info?.settings.ui_lang ?? 'en')
const activeLang = computed<Lang>(() => (props.lang === 'fr' || props.lang === 'en' ? props.lang : ctx?.lang.value ?? primaryLang.value))
const q = computed(() => props.it.q)
const modelCode = computed(() => tx(q.value.model_answer, activeLang.value, primaryLang.value))
const x = computed(() => props.it.answer ?? {})
const done = computed(() => itemDone(props.it))
const r = computed(() => itemRatio(props.it))
const opts = computed(() => q.value.options ?? [])
const note = ref('')
const graded = computed(() => props.it.grading)

type Tone = 'success' | 'warning' | 'error'
const verdict = computed<{ color: Tone; text: string }>(() => {
  if (props.it.grading?.status === 'error') return { color: 'error', text: t('exam.gradeError') }
  if (!done.value) return { color: 'warning', text: t('exam.toGrade') }
  return { color: r.value >= 0.8 ? 'success' : r.value >= 0.5 ? 'warning' : 'error', text: fmtPct(r.value) }
})
const confErr = computed(() => done.value && r.value < 0.5 && x.value.confidence === 'sure')

const keySet = computed(() => new Set<number>(([] as number[]).concat((q.value.key as number | number[] | undefined) ?? [])))
const mine = computed(() => new Set<number>(([] as number[]).concat((x.value.choice as number | number[] | null | undefined) ?? [])))
const boolKey = computed(() => (Array.isArray(q.value.key) ? (q.value.key as boolean[]) : []))
const boolMine = computed(() => (Array.isArray(x.value.choice) ? (x.value.choice as (boolean | null)[]) : []))
const orderMine = computed(() => (Array.isArray(x.value.choice) ? (x.value.choice as number[]) : []))
const orderKey = computed(() => (Array.isArray(q.value.key) ? (q.value.key as number[]) : []))
const hotspotMine = computed(() => (typeof x.value.choice === 'string' && x.value.choice ? x.value.choice : null))
const hotspotKey = computed(() => (typeof q.value.key === 'string' && q.value.key ? q.value.key : null))

const codeMine = computed(() => (typeof x.value.choice === 'string' && x.value.choice ? x.value.choice : '–'))
const codeKey = computed(() => {
  const k = q.value.key
  if (k == null) return '–'
  return Array.isArray(k) ? k.map((v) => String(v)).join(' / ') : String(k)
})
const codeOk = computed(() => r.value >= 0.8 || (props.it.auto?.pts != null && props.it.auto.pts === props.it.auto.max))

/** Both parsons key/answer shapes (number[] and ParsonsLine[]) normalize here. */
function parsonLines(v: unknown, indent: boolean): ParsonsLine[] {
  if (!Array.isArray(v)) return []
  const out: ParsonsLine[] = []
  for (const e of v) {
    if (typeof e === 'number') out.push({ line: e, indent: 0 })
    else if (e && typeof e === 'object' && typeof (e as ParsonsLine).line === 'number') {
      const p = e as ParsonsLine
      out.push({ line: p.line, indent: indent ? (p.indent ?? 0) : 0 })
    }
  }
  return out
}
const parsonsMine = computed(() => parsonLines(x.value.choice, !!q.value.indent))
const parsonsKey = computed(() => parsonLines(q.value.key, !!q.value.indent))
const parsonsMatch = (pos: number, e: ParsonsLine) => {
  const k = parsonsKey.value[pos]
  return !!k && k.line === e.line && (!q.value.indent || k.indent === e.indent)
}

const rubric = computed(() =>
  (q.value.rubric ?? []).map((rb) => ({ rb, p: (graded.value?.points ?? []).find((e) => e.id === rb.id) })),
)
const sourceHref = (s: string) => {
  const m = /^(.*?\.\w+)(?:\s+p\.?\s*(\d+))?/.exec(s.trim())
  return m ? courseFileUrl(props.course, m[1] + (m[2] ? `#page=${m[2]}` : '')) : null
}
function send() {
  const v = note.value.trim()
  if (v) emit('contest', props.it.n, v)
}
</script>

<template>
  <article class="item" :class="{ conf: confErr }" :id="`q${it.n}`">
    <header class="ih">
      <span class="small"><b class="qn">Q{{ it.n }}</b> · <Tx :t="it.concept_title" v-bind="tp" /> · {{ $t(`exam.format.${q.format}`) }}</span>
      <span class="ih-tags">
        <UBadge :color="verdict.color">{{ verdict.text }}</UBadge>
        <UBadge v-if="x.confidence" :color="confErr ? 'error' : 'neutral'">{{ $t(`confidence.${x.confidence}`) }}</UBadge>
        <UBadge v-if="x.time_ms" color="neutral" variant="outline" class="num">{{ fmtClock(x.time_ms) }}</UBadge>
      </span>
    </header>
    <DiagramFigure
      v-if="q.diagram"
      :diagram-ref="q.diagram"
      :course="course"
      :lang="lang === 'both' ? undefined : lang"
      exam-mode
      :hotspot-targets="q.format === 'hotspot' ? q.targets : undefined"
      :selected-region="q.format === 'hotspot' && typeof x.choice === 'string' ? x.choice : null"
      :correct-region="q.format === 'hotspot' && typeof q.key === 'string' ? q.key : null"
      class="mb-3"
    />
    <div class="prompt"><QuestionText :t="q.prompt" v-bind="tp" /></div>

    <ul v-if="['mcq', 'pick_false', 'multi'].includes(q.format)" class="opts">
      <li v-for="(o, i) in opts" :key="i" class="opt" :class="{ key: keySet.has(i), wrong: !keySet.has(i) && mine.has(i) }">
        <span class="l">{{ LETTERS[i] }}</span>
        <span class="o"><QuestionText :t="o" v-bind="tp" /></span>
        <UBadge v-if="mine.has(i)" color="neutral">{{ $t('exam.yourChoice') }}</UBadge>
        <UBadge v-if="keySet.has(i)" color="success">{{ q.format === 'pick_false' ? $t('exam.falseOne') : $t('exam.correct') }}</UBadge>
      </li>
    </ul>
    <ul v-else-if="q.format === 'justify_options'" class="opts">
      <li v-for="(o, i) in opts" :key="i" class="opt" :class="boolMine[i] === boolKey[i] ? 'key' : 'wrong'">
        <span class="l">{{ LETTERS[i] }}</span>
        <span class="o"><QuestionText :t="o" v-bind="tp" /></span>
        <UBadge color="neutral">{{ $t('exam.you') }}: {{ boolMine[i] == null ? '–' : boolMine[i] ? $t('quiz.true') : $t('quiz.false') }}</UBadge>
        <UBadge color="success">{{ boolKey[i] ? $t('quiz.true') : $t('quiz.false') }}</UBadge>
      </li>
    </ul>
    <template v-else-if="q.format === 'order'">
      <p class="small">
        {{ $t('exam.yourOrder') }}: <span class="mono">{{ orderMine.map((i) => LETTERS[i]).join(' ') || '–' }}</span> ·
        {{ $t('exam.correctOrder') }}: <span class="mono">{{ orderKey.map((i) => LETTERS[i]).join(' ') }}</span>
      </p>
      <ol type="A" class="small olist"><li v-for="(o, i) in opts" :key="i"><QuestionText :t="o" v-bind="tp" /></li></ol>
    </template>
    <ul v-else-if="q.format === 'label_diagram'" class="opts">
      <li
        v-for="(ki, pinIdx) in orderKey"
        :key="pinIdx"
        class="opt"
        :class="orderMine[pinIdx] === ki ? 'key' : 'wrong'"
      >
        <span class="l">{{ pinIdx + 1 }}</span>
        <span class="o">
          <template v-if="orderMine[pinIdx] != null && opts[orderMine[pinIdx]]">
            <b>{{ LETTERS[orderMine[pinIdx]] }}</b> · <QuestionText :t="opts[orderMine[pinIdx]]" v-bind="tp" />
          </template>
          <span v-else class="muted">–</span>
        </span>
        <UBadge color="success">
          {{ LETTERS[ki] }}<template v-if="opts[ki]"> · <QuestionText :t="opts[ki]" v-bind="tp" no-tag /></template>
        </UBadge>
      </li>
    </ul>
    <ul v-else-if="q.format === 'hotspot'" class="opts">
      <li class="opt" :class="hotspotMine && hotspotMine === hotspotKey ? 'key' : 'wrong'">
        <span class="o">
          {{ $t('exam.yourRegion') }}:
          <span class="mono">{{ hotspotMine ?? '–' }}</span>
        </span>
        <UBadge v-if="hotspotMine" :color="hotspotMine === hotspotKey ? 'success' : 'error'">
          {{ $t('exam.yourChoice') }}
        </UBadge>
        <UBadge v-if="hotspotKey" color="success">
          {{ $t('exam.correctRegion') }}: {{ hotspotKey }}
        </UBadge>
      </li>
    </ul>

    <template v-else-if="q.format === 'code_trace'">
      <div v-if="q.language" class="p-label">{{ q.language }}</div>
      <pre v-if="q.code" class="snippet">{{ q.code }}</pre>
      <div class="out-block" :class="codeOk ? 'ok' : 'bad'">
        <span class="out-label">{{ $t('exam.yourOutput') }}</span>
        <pre class="out-val">{{ codeMine }}</pre>
      </div>
      <div class="out-block" :class="codeOk ? 'ok' : 'bad'">
        <span class="out-label">{{ $t('exam.expectedOutput') }}</span>
        <pre class="out-val">{{ codeKey }}</pre>
      </div>
    </template>
    <template v-else-if="q.format === 'parsons'">
      <p class="p-label">{{ $t('exam.parsons.yourSolution') }}</p>
      <ol v-if="parsonsMine.length" class="p-list">
        <li
          v-for="(e, pos) in parsonsMine"
          :key="pos"
          class="p-line"
          :class="parsonsMatch(pos, e) ? 'ok' : 'bad'"
          :style="{ paddingLeft: `${q.indent ? e.indent * 20 : 0}px` }"
        >
          <span class="p-n num">{{ pos + 1 }}</span>
          <code class="p-code"><Tx literal :t="opts[e.line]" v-bind="tp" /></code>
          <span class="p-check">{{ parsonsMatch(pos, e) ? '✓' : '✗' }}</span>
        </li>
      </ol>
      <p v-else class="muted small">–</p>
      <p class="p-label">{{ $t('exam.parsons.expectedSolution') }}</p>
      <ol v-if="parsonsKey.length" class="p-list expected">
        <li
          v-for="(e, pos) in parsonsKey"
          :key="pos"
          class="p-line"
          :style="{ paddingLeft: `${q.indent ? e.indent * 20 : 0}px` }"
        >
          <span class="p-n num">{{ pos + 1 }}</span>
          <code class="p-code"><Tx literal :t="opts[e.line]" v-bind="tp" /></code>
        </li>
      </ol>
      <p v-else class="muted small">–</p>
    </template>

    <template v-if="q.format === 'code_write'">
      <div v-if="x.text" class="code-review-block">
        <span class="p-label">{{ $t('exam.codeEditor.yourCode') }}</span>
        <CodeEditor readonly :model-value="x.text" :language="q.language" :filename="q.filename" :min-rows="4" />
      </div>
      <p v-else class="muted small">{{ $t('exam.noWritten') }}</p>
      <ExecResultsPanel
        v-if="it.exec"
        :result="it.exec"
        :title="$t('exam.sandbox.execSummary')"
        :default-open="false"
        class="mb-3"
      />
    </template>
    <div v-else-if="x.text" class="answer-text">{{ x.text }}</div>
    <p v-else-if="q.rubric?.length" class="muted small">{{ $t('exam.noWritten') }}</p>
    <ExecResultsPanel
      v-if="q.format !== 'code_write' && it.exec"
      :result="it.exec"
      :title="$t('exam.sandbox.execSummary')"
      :default-open="false"
      class="mb-3"
    />

    <p v-if="it.grading?.status === 'error'" class="err small"><InlineText :text="it.grading.error ?? ''" /></p>
    <div v-if="graded?.feedback" class="feedback"><b>{{ $t('exam.feedback') }}</b><QuestionText :t="graded.feedback" /></div>
    <div v-if="q.explanation" class="feedback"><b>{{ $t('quiz.why') }}</b><QuestionText :t="q.explanation" v-bind="tp" /></div>

    <Disclosure v-if="rubric.length" :open="done" tone="primary" class="disc">
      <template #label>{{ $t('exam.markingScheme') }}<span v-if="graded?.pts != null" class="muted num"> · {{ fmtNumber(graded.pts, 2) }}/{{ graded.max }}</span></template>
      <ul class="rub">
        <li v-for="{ rb, p } in rubric" :key="rb.id" :class="{ got: p && p.award === 1, half: p && p.award === 0.5, miss: p && p.award === 0 }">
          <span class="aw num">{{ p ? fmtNumber(p.award * rb.pts, 2) : '?' }}/{{ rb.pts }}</span>
          <span class="pt">
            <QuestionText :t="rb.point" v-bind="tp" />
            <q v-if="p?.evidence" class="ev">{{ p.evidence }}</q>
            <span v-if="p?.comment" class="cm"><QuestionText :t="p.comment" /></span>
          </span>
        </li>
      </ul>
    </Disclosure>
    <Disclosure :label="$t('exam.modelAndSources')" tone="primary" class="disc">
      <DiagramFigure
        v-if="q.solution_diagram"
        :diagram-ref="q.solution_diagram"
        :course="course"
        :lang="lang === 'both' ? undefined : lang"
        exam-mode
        class="mb-3"
      />
      <CodeEditor
        v-if="q.format === 'code_write' && modelCode"
        readonly
        :model-value="modelCode"
        :language="q.language"
        :filename="q.filename"
        :min-rows="4"
      />
      <div v-else class="model"><QuestionText :t="q.model_answer" v-bind="tp" /></div>
      <p v-if="it.sources?.length" class="small srcs">
        <template v-for="(s, i) in it.sources" :key="s">
          <a v-if="sourceHref(s)" :href="sourceHref(s)!" target="_blank" rel="noopener">{{ s }}</a><span v-else>{{ s }}</span><template v-if="i < it.sources.length - 1"> · </template>
        </template>
      </p>
    </Disclosure>

    <p v-if="it.contest" class="contest small">
      <b>{{ $t('exam.contested') }}</b> {{ it.contest.note }}<br />
      <template v-if="it.contest.resolution"><b>{{ $t('exam.resolution') }}</b> {{ it.contest.resolution }}</template>
      <span v-else class="muted">{{ $t('exam.awaitingReview') }}</span>
    </p>
    <Disclosure v-else-if="contestable && done && q.rubric?.length" :label="$t('exam.contest')" tone="primary" class="disc noprint">
      <form class="contest-form" @submit.prevent="send">
        <label class="contest-label" :for="`ct-${it.n}`"><span class="sr-only">{{ $t('exam.contestPh') }}</span><PolishButton v-model="note" kind="contest" /></label>
        <UTextarea :id="`ct-${it.n}`" v-model="note" autoresize :rows="3" class="w-full" :placeholder="$t('exam.contestPh')" />
        <UButton type="submit" size="xs" class="justify-self-start" :disabled="!note.trim()">{{ $t('exam.sendToGrader') }}</UButton>
      </form>
    </Disclosure>
  </article>
</template>

<style scoped>
.item {
  background: var(--surface);
  border: 1px solid var(--rule);
  border-radius: 12px;
  box-shadow: var(--shadow-xs);
  padding: 20px 22px;
  margin: 16px 0;
}
.item.conf { border-color: color-mix(in srgb, var(--bad) 40%, var(--rule)); }
.ih { display: flex; justify-content: space-between; gap: 10px; flex-wrap: wrap; color: var(--muted); margin-bottom: 10px; }
.qn { color: var(--ink); }
.ih-tags { display: flex; gap: 5px; flex-wrap: wrap; }
.prompt { font: 400 1.1rem/1.55 var(--serif); white-space: pre-wrap; overflow-wrap: anywhere; margin: 0 0 14px; }
.opts { list-style: none; padding: 0; margin: 0 0 12px; display: grid; gap: 6px; }
.opt { display: flex; gap: 10px; align-items: flex-start; padding: 8px 12px; border: 1px solid var(--rule); border-radius: var(--radius); font: 400 1rem/1.45 var(--serif); flex-wrap: wrap; }
.opt.key { border-color: var(--ok); background: var(--ok-soft); }
.opt.wrong { border-color: var(--bad); background: var(--bad-soft); }
.l { font: 600 var(--fs-sm)/1.6 var(--sans); color: var(--muted); }
.o { flex: 1; min-width: 160px; white-space: pre-wrap; }
.olist { margin: 0 0 12px; }
.answer-text { white-space: pre-wrap; overflow-wrap: anywhere; background: var(--surface-2); padding: 12px 14px; border-radius: var(--radius-s); font: italic 1rem/1.55 var(--serif); margin: 0 0 12px; }
.feedback { margin: 0 0 10px; font: 400 1rem/1.55 var(--serif); }
.err { color: var(--bad); }
details { margin-top: 8px; }
.disc { margin-top: 4px; }
.rub { list-style: none; padding: 0; margin: 8px 0; }
.rub li { display: flex; gap: 12px; padding: 8px 0; border-bottom: 1px dashed var(--rule); font-size: var(--fs-sm); line-height: 1.45; }
.rub .aw { font-weight: 700; min-width: 44px; }
.rub li.got .aw { color: var(--ok); }
.rub li.half .aw { color: var(--warn); }
.rub li.miss .aw { color: var(--bad); }
.pt { flex: 1; min-width: 0; overflow-wrap: anywhere; display: flex; flex-direction: column; gap: 3px; }
.ev { font: italic .95rem/1.45 var(--serif); color: var(--ink-2); }
.cm { color: var(--muted); }
.model { font: 400 1rem/1.55 var(--serif); white-space: pre-wrap; overflow-wrap: anywhere; }
.srcs { color: var(--muted); }
.contest { background: var(--warn-soft); padding: 8px 12px; border-radius: var(--radius-s); margin-top: 12px; }
.contest-form { display: grid; gap: 8px; margin-top: 8px; }
.contest-label { display: flex; align-items: center; justify-content: flex-end; }
@media (max-width: 480px) { .item { padding: 14px; } .o { min-width: 0; } }
.snippet { margin: 0 0 10px; padding: 10px 12px; border: 1px solid var(--rule); border-radius: var(--radius-s); background: var(--surface-2); color: var(--ink); font: 400 .875rem/1.6 var(--mono); white-space: pre-wrap; overflow-wrap: anywhere; }
.out-block { border: 1px solid var(--rule); border-radius: 8px; padding: 9px 12px; margin-bottom: 8px; background: var(--surface-2); }
.out-block.ok { border-color: color-mix(in srgb, var(--ok) 45%, var(--rule)); background: var(--ok-soft); }
.out-block.bad { border-color: color-mix(in srgb, var(--bad) 45%, var(--rule)); background: var(--bad-soft); }
.out-label { display: block; color: var(--muted); font: 600 var(--fs-xs) var(--sans); }
.out-val { margin: 4px 0 0; white-space: pre-wrap; overflow-wrap: anywhere; font: 400 .875rem/1.55 var(--mono); }
.out-block.ok .out-val { color: var(--ok); }
.out-block.bad .out-val { color: var(--bad); }
.p-label { margin: 10px 0 6px; font: 600 var(--fs-sm) var(--sans); color: var(--muted); }
.p-list { list-style: none; margin: 0 0 10px; padding: 0; display: grid; gap: 4px; }
.p-line { display: flex; align-items: flex-start; gap: 10px; padding: 5px 8px; border: 1px solid var(--rule); border-radius: var(--radius-s); background: var(--surface-2); }
.p-line.ok { border-color: var(--ok); }
.p-line.bad { border-color: var(--bad); }
.p-n { flex: none; color: var(--muted); font: 600 var(--fs-xs)/1.6 var(--mono); }
.p-code { flex: 1; min-width: 0; white-space: pre-wrap; overflow-wrap: anywhere; font: 400 .875rem/1.6 var(--mono); }
.p-check { flex: none; font-weight: 700; }
.p-line.ok .p-check { color: var(--ok); }
.p-line.bad .p-check { color: var(--bad); }
.p-list.expected .p-line { border-color: var(--rule); }
.code-review-block { display: grid; gap: 4px; margin: 0 0 12px; }
@media print { .item { break-inside: avoid; border: 0; padding: 0; } }
</style>
