<script setup lang="ts">
// #slice rewards
import { cue } from '~/lib/rewards/audio'
// #end rewards
import { computed, nextTick, onBeforeUnmount, onMounted, reactive, ref } from 'vue'
import { onBeforeRouteLeave } from 'vue-router'
import { useI18n } from 'vue-i18n'
import ExamTimer from './ExamTimer.vue'
import QuestionInputs from './QuestionInputs.vue'
import DiagramFigure from '~/components/lesson/DiagramFigure.vue'
import CarrelSegmented from '~/components/ui/CarrelSegmented.vue'
import QuestionText from '../QuestionText.vue'
import { api } from '~/api/client'
import type { Attempt, Confidence, ItemAnswer } from '~/api/types'
import { CONFIDENCE, isAnswered, txProps } from './common'
import { confirmDialog } from '~/stores/confirm'
import { useCourse } from '~/stores/course'
import { reportError } from '~/stores/toasts'
import { store } from '~/lib/storage'

const props = defineProps<{ attempt: Attempt }>()
const emit = defineEmits<{ update: [a: Attempt] }>()
const { t } = useI18n()
const ctx = useCourse()

interface Draft {
  answers: Record<number, ItemAnswer>
  times: Record<number, number>
  cur: number
}
const key = `carrel-exam-draft-${ctx.id.value}-${props.attempt.id}`
const saved = store.get<Draft>(key)
function initialDraft(): Draft {
  if (saved) return saved
  const answers: Record<number, ItemAnswer> = {}
  const times: Record<number, number> = {}
  for (const item of props.attempt.items) {
    if (item.answer) {
      const { time_ms, ...rest } = item.answer
      answers[item.n] = JSON.parse(JSON.stringify(rest)) as ItemAnswer
      if (typeof time_ms === 'number' && time_ms > 0) times[item.n] = time_ms
    }
  }
  return { answers, times, cur: 0 }
}
const draft = reactive<Draft>(initialDraft())
const items = computed(() => props.attempt.items)
const cur = ref(items.value.length ? Math.max(0, Math.min(draft.cur || 0, items.value.length - 1)) : 0)
let shownAt = Date.now()
const submitting = ref(false)
let confirmingSubmit = false
const draftSavedAt = ref(false)
let savedBadgeTimer: ReturnType<typeof setTimeout> | null = null
let serverSyncTimer: ReturnType<typeof setTimeout> | null = null
const tp = computed(() => txProps(props.attempt.lang))

function buildSubmitBody() {
  return {
    items: items.value.map((i) => ({
      n: i.n,
      answer: { ...(draft.answers[i.n] ?? {}), time_ms: Math.round(draft.times[i.n] ?? 0) },
    })),
  }
}

function syncDraftToServer() {
  if (props.attempt.status !== 'in_progress' || submitting.value) return
  void api.updateAttemptDraft(ctx.id.value, props.attempt.id, buildSubmitBody()).catch(() => {
    /* localStorage holds the draft if offline or busy */
  })
}

function scheduleServerDraftSync() {
  if (props.attempt.status !== 'in_progress' || submitting.value) return
  if (serverSyncTimer) clearTimeout(serverSyncTimer)
  serverSyncTimer = setTimeout(() => {
    serverSyncTimer = null
    syncDraftToServer()
  }, 1200)
}

function save() {
  store.set(key, draft)
  draftSavedAt.value = true
  if (savedBadgeTimer) clearTimeout(savedBadgeTimer)
  savedBadgeTimer = setTimeout(() => {
    draftSavedAt.value = false
  }, 1800)
  scheduleServerDraftSync()
}

const confidenceItems = computed(() => CONFIDENCE.map((c) => ({ label: t(`confidence.${c}`), value: c })))
function ans(n: number): ItemAnswer {
  // Read back Vue’s proxy. Returning a newly assigned plain object leaves
  // the first choice and confidence invisible to the progress counter.
  draft.answers[n] ??= {}
  return draft.answers[n]!
}
const it = computed(() => items.value[cur.value] ?? null)
const x = computed<ItemAnswer>(() => (it.value ? ans(it.value.n) : {}))
const answeredCount = computed(() => items.value.filter((i) => isAnswered(i, draft.answers[i.n])).length)

function flushTime() {
  if (!it.value) return
  const n = it.value.n
  if (!document.hidden) draft.times[n] = (draft.times[n] ?? 0) + (Date.now() - shownAt)
  shownAt = Date.now()
  store.set(key, draft)
}

const onVis = () => {
  if (document.hidden) flushTime()
  else shownAt = Date.now()
}

function onKeydown(e: KeyboardEvent) {
  const target = e.target as HTMLElement | null
  if (target?.closest?.('.cm-editor')) return
  if (document.querySelector('[role="dialog"]')) return

  if ((e.metaKey || e.ctrlKey) && e.key === 'Enter') {
    e.preventDefault()
    void submit(false)
    return
  }

  const editing = !!target && (target.isContentEditable || /^(INPUT|TEXTAREA|SELECT)$/.test(target.tagName))
  if (e.altKey && e.key === 'ArrowLeft') {
    e.preventDefault()
    go(cur.value - 1)
  } else if (e.altKey && e.key === 'ArrowRight') {
    e.preventDefault()
    go(cur.value + 1)
  } else if (!editing && !e.metaKey && !e.ctrlKey && !e.altKey) {
    if (e.key === 'ArrowLeft') {
      e.preventDefault()
      go(cur.value - 1)
    } else if (e.key === 'ArrowRight') {
      e.preventDefault()
      go(cur.value + 1)
    }
  }
}

onMounted(() => {
  document.addEventListener('visibilitychange', onVis)
  window.addEventListener('keydown', onKeydown)
})

onBeforeUnmount(() => {
  document.removeEventListener('visibilitychange', onVis)
  window.removeEventListener('keydown', onKeydown)
  if (savedBadgeTimer) clearTimeout(savedBadgeTimer)
  const hadPendingSync = serverSyncTimer !== null
  if (serverSyncTimer) {
    clearTimeout(serverSyncTimer)
    serverSyncTimer = null
  }
  if (!submitting.value) {
    flushTime()
    if (hadPendingSync) syncDraftToServer()
  }
})

onBeforeRouteLeave(async () => {
  if (submitting.value || !items.value.length || props.attempt.status !== 'in_progress') return true
  flushTime()
  return confirmDialog({
    title: t('ux.confirmLeaveExam'),
    confirmLabel: t('ux.leaveAnyway'),
    cancelLabel: t('ux.stay'),
  })
})

function go(i: number) {
  if (i < 0 || i >= items.value.length) return
  flushTime()
  cur.value = i
  draft.cur = i
  save()
  window.scrollTo(0, 0)
  void nextTick(() => {
    const q = items.value[i]
    if (q) document.getElementById(`qh-${q.n}`)?.focus({ preventScroll: true })
  })
}

function setConf(c: Confidence) {
  x.value.confidence = c
  save()
}

async function submit(auto: boolean) {
  if (submitting.value) return
  if (!auto && confirmingSubmit) return
  flushTime()
  if (!auto) {
    confirmingSubmit = true
    let ok = false
    try {
      const missing = items.value.filter((i) => !isAnswered(i, draft.answers[i.n])).map((i) => i.n)
      const msg = missing.length ? t('exam.confirmIncomplete', { list: missing.join(', ') }) : t('exam.confirmSubmit')
      ok = await confirmDialog({ title: msg, confirmLabel: t('exam.submit') })
    } finally {
      confirmingSubmit = false
    }
    if (!ok || submitting.value) return
  }
  if (serverSyncTimer) {
    clearTimeout(serverSyncTimer)
    serverSyncTimer = null
  }
  submitting.value = true
  try {
    const a = await api.submitAttempt(ctx.id.value, props.attempt.id, buildSubmitBody())
    store.del(key)
    emit('update', a)
    // #slice rewards
    cue('complete')
    // #end rewards
  } catch (e) {
    submitting.value = false
    reportError(e, t('exam.submitFailed'))
  }
}
</script>

<template>
  <div class="runner" :class="{ wide: it?.q.format === 'code_write' }">
    <UAlert v-if="!it" color="warning" icon="i-lucide-circle-alert" :description="$t('ux.examEmpty')" />

    <template v-else>
      <div class="runner-top">
        <ExamTimer :started="attempt.started!" :limit-min="attempt.limit_min" @expire="submit(true)" />
        <span class="small muted num">{{ $t('ux.answeredOf', { done: answeredCount, total: items.length }) }}</span>
        <span class="draft-status small muted" role="status" aria-live="polite">
          <template v-if="draftSavedAt">
            <UIcon name="i-lucide-check" class="size-3.5 text-success" aria-hidden="true" />
            {{ $t('ux.draftSaved') }}
          </template>
        </span>
      </div>

      <div class="qnav-row">
        <nav class="qnav" :aria-label="$t('exam.questions')">
          <button
            v-for="(o, i) in items"
            :key="o.n"
            type="button"
            class="num"
            :class="{ done: isAnswered(o, draft.answers[o.n]), cur: i === cur }"
            :aria-current="i === cur ? 'step' : undefined"
            :aria-label="$t('exam.goTo', { n: o.n }) + (isAnswered(o, draft.answers[o.n]) ? ` (${$t('ux.answered')})` : '')"
            @click="go(i)"
          >
            {{ o.n }}
          </button>
        </nav>
      </div>

      <Transition name="crl-tab">
      <article :key="it.n" class="q sheet" :aria-labelledby="`qh-${it.n}`">
        <header :id="`qh-${it.n}`" class="qhead" tabindex="-1">
          <span>{{ $t('exam.questionOf', { n: it.n, total: items.length }) }} · {{ $t(`exam.format.${it.q.format}`) }}</span>
          <span class="num">{{ $t('exam.points', it.points) }} · {{ $t('exam.about', { min: it.q.minutes || 3 }) }}</span>
        </header>
        <DiagramFigure
          v-if="it.q.diagram"
          :diagram-ref="it.q.diagram"
          :course="ctx.id.value"
          :lang="attempt.lang === 'both' ? undefined : attempt.lang"
          exam-mode
          :hotspot-targets="it.q.format === 'hotspot' ? it.q.targets : undefined"
          :selected-region="it.q.format === 'hotspot' && typeof x.choice === 'string' ? x.choice : null"
          class="mb-4"
          @select-region="(regionId: string) => { if (it!.q.format === 'hotspot') { x.choice = regionId; save() } }"
        />
        <div class="prompt"><QuestionText :t="it.q.prompt" v-bind="tp" /></div>
        <QuestionInputs
          :key="it.n"
          :q="it.q"
          :answer="x"
          :lang="attempt.lang"
          :n="it.n"
          :course-id="ctx.id.value"
          :attempt-id="attempt.id"
          @change="save"
        />
        <div class="conf">
          <span id="conf-l" class="label">{{ $t('exam.confidence') }}</span>
          <CarrelSegmented
            :model-value="x.confidence ?? ''"
            :items="confidenceItems"
            size="xs"
            aria-labelledby="conf-l"
            @update:model-value="(v) => setConf(v as Confidence)"
          />
        </div>
      </article>
      </Transition>

      <div class="nav row">
        <UButton class="nav-step" icon="i-lucide-arrow-left" :disabled="cur === 0" :aria-label="$t('common.previous')" @click="go(cur - 1)"><span class="nav-lbl">{{ $t('common.previous') }}</span></UButton>
        <span class="nav-progress small muted num" aria-live="polite">{{ answeredCount }}/{{ items.length }}</span>
        <UButton class="nav-step" trailing-icon="i-lucide-arrow-right" :disabled="cur === items.length - 1" :aria-label="$t('common.next')" @click="go(cur + 1)"><span class="nav-lbl">{{ $t('common.next') }}</span></UButton>
        <span class="nav-hint small muted">
          <kbd>←</kbd><kbd>→</kbd> {{ $t('exam.kbdMove') }}
          <span class="sep">·</span>
          <kbd>A</kbd>–<kbd>D</kbd> {{ $t('exam.kbdPick') }}
          <span class="sep">·</span>
          <kbd>Ctrl</kbd>+<kbd>↵</kbd> {{ $t('exam.kbdSubmit') }}
        </span>
        <span class="spacer"></span>
        <UButton class="nav-submit" color="primary" variant="solid" :loading="submitting" data-agent-confirm @click="submit(false)">
          {{ $t('exam.submit') }}
        </UButton>
      </div>
    </template>
  </div>
</template>

<style scoped>
.runner { max-width: 820px; margin: 8px auto 0; min-width: 0; width: 100%; transition: max-width var(--t) var(--ease); }
.runner.wide { max-width: 960px; }
.runner-top { display: flex; align-items: center; justify-content: space-between; gap: 8px 14px; flex-wrap: wrap; margin-bottom: 18px; }
.draft-status { display: inline-flex; align-items: center; gap: 4px; min-height: 20px; }
.qnav-row { display: flex; align-items: flex-start; justify-content: space-between; gap: 10px; margin: 4px 0 18px; }
.qnav { display: flex; flex-wrap: wrap; gap: 6px; flex: 1; min-width: 0; }

.qnav button {
  display: inline-flex; align-items: center; justify-content: center;
  min-width: 38px; height: 38px; padding: 0 9px; border-radius: 8px; border: 1px solid var(--rule);
  background: var(--surface); cursor: pointer;
  font: 500 var(--fs-sm) var(--sans); color: var(--muted);
  transition: border-color var(--t-fast), background-color var(--t-fast), color var(--t-fast);
}
.qnav button:hover { border-color: var(--rule-strong); background: var(--surface-2); color: var(--ink); }
.qnav button.done { background: var(--primary-soft); border-color: var(--primary-line); color: var(--primary); font-weight: 600; }
.qnav button.cur { border-color: var(--primary); background: var(--primary); color: var(--primary-ink); font-weight: 600; }
@media (pointer: coarse) { .qnav { gap: 8px; } .qnav button { min-width: 44px; height: 44px; } }
.q { padding: 24px clamp(16px, 3.5vw, 32px); border-radius: var(--radius-xl); box-shadow: var(--shadow-s); width: 100%; min-width: 0; }
.qhead { display: flex; justify-content: space-between; gap: 6px 10px; flex-wrap: wrap; font-size: var(--fs-sm); color: var(--muted); margin-bottom: 16px; padding-bottom: 11px; border-bottom: 1px solid var(--rule); font-variant-numeric: tabular-nums; }
.qhead > :first-child { font-weight: 600; color: var(--primary); }
.qhead:focus { outline: none; }
.prompt { font: 550 clamp(1.14rem, 1rem + 0.55vw, 1.4rem)/1.45 var(--serif); overflow-wrap: anywhere; white-space: pre-wrap; margin: 0 0 20px; color: var(--ink); }
.conf { display: flex; align-items: center; gap: 12px; flex-wrap: wrap; margin-top: 20px; padding-top: 14px; border-top: 1px solid var(--rule); }
.conf .label { margin: 0; }
.nav { margin-top: 20px; }
.nav .nav-step, .nav .nav-submit { min-height: 40px; padding-inline: 14px; }
.nav-progress { display: none; white-space: nowrap; }
.nav-hint { display: inline-flex; align-items: center; gap: 5px; flex-wrap: wrap; margin-left: 6px; font-size: var(--fs-xs); }
.nav-hint .sep { color: var(--faint); margin: 0 2px; }
@media (max-width: 860px) { .nav-hint { display: none; } }
@media (max-width: 640px) {
  .q { padding: 16px 14px; }
  .nav {
    position: sticky; bottom: 0; z-index: 25; flex-wrap: nowrap; align-items: center; gap: 8px;
    margin: 18px calc(-1 * var(--gutter)) 0;
    padding: 10px var(--gutter) max(10px, env(safe-area-inset-bottom));
    background: var(--bg);
    border-top: 1px solid var(--rule);
  }
  .nav-progress { display: inline-block; min-width: 34px; text-align: center; }
  .nav .nav-step, .nav .nav-submit { min-height: 44px; flex: none; padding-inline: 9px; }
  .nav-submit { margin-left: auto; }
  .nav .spacer { display: none; }
}
@media (max-width: 480px) {
  .nav-step { min-width: 44px; justify-content: center; }
  .draft-status { font-size: var(--fs-xs); }
  .draft-status:empty { display: none; }
  .nav-lbl { display: none; }
}
</style>
