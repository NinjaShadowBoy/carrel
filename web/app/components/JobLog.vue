<script setup lang="ts">
// Structured live activity feed for a job (GET /jobs/:jid + job.log / job.usage SSE).
// Zero v-html: all tool output, thinking text, and diffs use pure Vue text interpolation.
import { computed, nextTick, onMounted, reactive, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import type { RouteLocationRaw } from 'vue-router'
import type { Job, JobLogEntry } from '../api/types'
import { isActive, liveUsage, loadLog, logs } from '../stores/jobs'
import { elapsed, fmtClock, fmtCompact, fmtUsage } from '../lib/format'
import { useNow } from '../lib/now'
import CopyButton from './ui/CopyButton.vue'
import Disclosure from './ui/Disclosure.vue'

const props = withDefaults(defineProps<{ job: Job; tail?: number; compact?: boolean }>(), {
  tail: 200,
  compact: false,
})

const { t } = useI18n()
const now = useNow(1000)
const box = ref<HTMLElement | null>(null)
const atBottom = ref(true)
const thinkingOverrides = reactive<Record<string, boolean>>({})
const toolOverrides = reactive<Record<string, boolean>>({})

const allLines = computed(() => logs[props.job.id] ?? [])
const lines = computed(() => allLines.value.slice(-props.tail))
const jobRunning = computed(() => isActive(props.job))

const liveU = computed(() => liveUsage[props.job.id])
const elapsedLabel = computed(() => {
  void now.value
  if (liveU.value?.elapsed_ms !== undefined && liveU.value.elapsed_ms >= 0) {
    return fmtClock(liveU.value.elapsed_ms)
  }
  return fmtClock(elapsed(props.job.started ?? props.job.created, jobRunning.value ? null : props.job.finished))
})

const tokenBadge = computed(() => {
  const u = liveU.value
  if (u && (u.input_tokens !== undefined || u.output_tokens !== undefined)) {
    const parts = [
      t('jobs.tokensIn', { n: fmtCompact(u.input_tokens ?? 0) }),
      t('jobs.tokensOut', { n: fmtCompact(u.output_tokens ?? 0) }),
    ]
    if (u.cache_read_tokens && u.cache_read_tokens > 0) {
      parts.push(t('jobs.usageCached', { n: fmtCompact(u.cache_read_tokens) }))
    }
    return parts.join(' ')
  }
  return props.job.usage ? fmtUsage(props.job.usage) : ''
})

const latestChecklist = computed(() => {
  for (let i = allLines.value.length - 1; i >= 0; i--) {
    const e = allLines.value[i]!
    if (e.activity === 'substep' && e.checklist?.length) {
      const done = e.checklist.filter((it) => it.status === 'done' || it.status === 'completed').length
      return { items: e.checklist, done, total: e.checklist.length, label: e.label }
    }
  }
  return null
})

const copyText = computed(() =>
  lines.value
    .map((l) => {
      if (l.activity === 'tool') {
        const head = [l.name, l.target].filter(Boolean).join(' ') || l.text
        return l.preview ? `› ${head}\n${l.preview}` : `› ${head}`
      }
      if (l.activity === 'failover') return `⇄ ${failoverText(l)}`
      if (l.activity === 'file_changed') return `• ${l.action ? `${l.action} ` : ''}${l.path || l.text}`
      const pfx = l.kind === 'tool' ? '› ' : l.kind === 'error' ? '! ' : l.kind === 'info' ? '· ' : ''
      return `${pfx}${l.text}`
    })
    .join('\n'),
)

function entryKey(e: JobLogEntry, idx: number): string {
  return e.call_id ? `call:${e.call_id}` : `${e.activity ?? e.kind}:${idx}:${e.t}`
}

function fmtDuration(ms?: number): string {
  if (ms === undefined || ms < 0) return ''
  if (ms < 1000) return `${Math.round(ms)} ms`
  return `${(ms / 1000).toFixed(1)} s`
}

function isThinkingStreaming(idx: number): boolean {
  return jobRunning.value && idx === lines.value.length - 1
}

function thinkingOpen(e: JobLogEntry, idx: number): boolean {
  const k = entryKey(e, idx)
  if (thinkingOverrides[k] !== undefined) return thinkingOverrides[k]!
  return isThinkingStreaming(idx)
}

function setThinkingOpen(e: JobLogEntry, idx: number, open: boolean) {
  thinkingOverrides[entryKey(e, idx)] = open
}

function thinkingLabel(e: JobLogEntry, idx: number): string {
  if (isThinkingStreaming(idx)) return e.label?.trim() || t('jobs.thinkingStep')
  if (e.duration_ms !== undefined && e.duration_ms > 0) {
    return t('jobs.thoughtFor', { s: (e.duration_ms / 1000).toFixed(1) })
  }
  return e.label?.trim() || t('jobs.thinking')
}

function toolState(e: JobLogEntry): 'running' | 'ok' | 'error' {
  if (e.exit_code !== undefined && e.exit_code !== 0) return 'error'
  if (e.kind === 'error') return 'error'
  if (e.phase === 'end') return 'ok'
  return jobRunning.value ? 'running' : 'ok'
}

const HUMAN_TOOL_NAMES: Record<string, string> = {
  read: 'Read file',
  read_file: 'Read file',
  view_file: 'Read file',
  write: 'Write file',
  write_file: 'Write file',
  edit: 'Edit file',
  edit_file: 'Edit file',
  str_replace: 'Edit file',
  bash: 'Run command',
  shell: 'Run command',
  run_command: 'Run command',
  exec: 'Run command',
  grep: 'Search text',
  grep_search: 'Search text',
  glob: 'Find files',
  find_by_name: 'Find files',
  list: 'List folder',
  list_dir: 'List folder',
  web_search: 'Search the web',
  search_web: 'Search the web',
  web_fetch: 'Read web page',
}

function humanizeToolName(raw?: string): string {
  if (!raw) return ''
  const key = raw.trim().toLowerCase()
  return HUMAN_TOOL_NAMES[key] ?? raw.replaceAll('_', ' ')
}

function toolTitle(e: JobLogEntry): string {
  if (e.name) return humanizeToolName(e.name)
  return e.text || e.target || 'Step'
}

function toolTarget(e: JobLogEntry): string {
  if (e.name && e.target) return e.target
  return ''
}

function hasToolDetail(e: JobLogEntry): boolean {
  return !!(e.preview || (e.name && e.text && e.text !== e.name && e.text !== `${e.name} ${e.target ?? ''}`.trim()))
}

function toolDetail(e: JobLogEntry): string {
  return e.preview || e.text
}

function toolOpen(e: JobLogEntry, idx: number): boolean {
  return toolOverrides[entryKey(e, idx)] ?? false
}

function setToolOpen(e: JobLogEntry, idx: number, open: boolean) {
  toolOverrides[entryKey(e, idx)] = open
}

function failoverText(e: JobLogEntry): string {
  const to = [e.to_provider, e.to_model].filter(Boolean).join(' · ') || e.text
  if (e.from_provider) return t('jobs.failoverFrom', { from: e.from_provider, to })
  return t('jobs.failover', { provider: to })
}

function checklistIcon(status: string): string {
  if (status === 'done' || status === 'completed') return 'i-lucide-check-circle-2'
  if (status === 'in_progress' || status === 'running') return 'i-lucide-loader-circle'
  if (status === 'failed' || status === 'error') return 'i-lucide-x-circle'
  return 'i-lucide-circle'
}

function resolveFileTarget(entry: JobLogEntry): RouteLocationRaw | null {
  const course = props.job.course
  if (!course) return null
  const refStr = (entry.target_ref || entry.path || '').replaceAll('\\', '/').replace(/^\/+/, '')
  if (!refStr) return null
  const lessonColon = /^lesson:([^/]+)/.exec(refStr)
  if (lessonColon?.[1]) return { name: 'lesson', params: { id: course, lid: lessonColon[1] } }
  const lessonPath = /(?:^|\/)lessons\/([^/]+)/.exec(refStr)
  if (lessonPath?.[1]) return { name: 'lesson', params: { id: course, lid: lessonPath[1] } }
  const attemptColon = /^attempt:([^/]+)/.exec(refStr)
  if (attemptColon?.[1]) return { name: 'attempt', params: { id: course, aid: attemptColon[1] } }
  if (refStr === 'glossary' || refStr.endsWith('glossary.json')) return { name: 'glossary', params: { id: course } }
  if (refStr.startsWith('reference') || refStr.includes('/reference/')) return { name: 'reference', params: { id: course } }
  if (refStr.startsWith('exam') || refStr.includes('/exam/')) return { name: 'practice', params: { id: course } }
  if (refStr.endsWith('materials.json') || refStr.includes('/digest/')) return { name: 'sources', params: { id: course } }
  if (refStr.endsWith('syllabus.json') || refStr.endsWith('course.json') || refStr.endsWith('mission.md')) {
    return { name: 'learn', params: { id: course } }
  }
  return null
}

function compactLine(e: JobLogEntry): string {
  if (e.activity === 'thinking') return e.label?.trim() || t('jobs.thinkingStep')
  if (e.activity === 'tool') return [humanizeToolName(e.name), e.target].filter(Boolean).join(' ') || e.text
  if (e.activity === 'file_changed') return [e.action, e.path].filter(Boolean).join(' ') || e.text
  if (e.activity === 'failover') return failoverText(e)
  if (e.activity === 'substep') return e.label?.trim() || e.text
  return e.text
}

function onScroll() {
  const el = box.value
  if (!el) return
  atBottom.value = el.scrollHeight - el.scrollTop - el.clientHeight <= 32
}

async function scrollToBottom(force = false) {
  await nextTick()
  const el = box.value
  if (!el) return
  if (force || atBottom.value) {
    el.scrollTop = el.scrollHeight
    atBottom.value = true
  }
}

onMounted(() => {
  if (!logs[props.job.id]) void loadLog(props.job.id)
  void scrollToBottom(true)
})

const streamSignature = computed(() => {
  const last = lines.value[lines.value.length - 1]
  return `${lines.value.length}:${last?.text.length ?? 0}:${last?.phase ?? ''}:${last?.preview?.length ?? 0}`
})
watch(streamSignature, () => {
  void scrollToBottom(false)
})
</script>

<template>
  <div class="job-log-wrap" :class="{ compact }">
    <div v-if="!compact && (lines.length || jobRunning || tokenBadge)" class="telemetry">
      <div class="tel-metrics tabular-nums">
        <span class="tel-item">
          <UIcon name="i-lucide-clock" class="size-3 shrink-0" aria-hidden="true" />
          {{ elapsedLabel }}
        </span>
        <span v-if="tokenBadge" class="tel-item">{{ tokenBadge }}</span>
        <span v-if="jobRunning" class="tel-live">
          <span class="tel-dot" aria-hidden="true" />
          {{ t('jobs.live') }}
        </span>
      </div>
      <CopyButton v-if="lines.length" :text="copyText" :label="t('ux.copyLog')" size="xs" />
    </div>

    <div v-if="!compact && latestChecklist" class="checklist-card">
      <div class="checklist-head">
        <span>{{ latestChecklist.label || t('jobs.planProgress', { done: latestChecklist.done, total: latestChecklist.total }) }}</span>
        <UBadge color="neutral" variant="soft" size="xs" class="tabular-nums">
          {{ latestChecklist.done }}/{{ latestChecklist.total }}
        </UBadge>
      </div>
      <ul class="checklist-items">
        <li v-for="(item, ci) in latestChecklist.items" :key="ci" :class="`ck-${item.status}`">
          <UIcon
            :name="checklistIcon(item.status)"
            class="size-3.5 shrink-0"
            :class="{ 'animate-spin motion-reduce:animate-none': item.status === 'in_progress' || item.status === 'running' }"
            aria-hidden="true"
          />
          <span>{{ item.text }}</span>
        </li>
      </ul>
    </div>

    <div class="log-viewport">
      <ol
        ref="box"
        class="log"
        :class="{ compact }"
        aria-live="polite"
        :aria-label="t('jobs.log')"
        @scroll.passive="onScroll"
      >
        <li v-if="!lines.length" class="muted empty-line">{{ t('jobs.noLog') }}</li>

        <template v-for="(l, i) in lines" :key="entryKey(l, i)">
          <!-- Compact mode: concise single-line rows for inline embeds -->
          <li v-if="compact" class="compact-row" :class="[l.activity ?? l.kind]">
            <span class="k" aria-hidden="true">{{ l.activity === 'failover' ? '⇄' : l.kind === 'tool' || l.activity === 'tool' ? '›' : l.kind === 'error' ? '!' : '·' }}</span>
            <span class="tx">{{ compactLine(l) }}</span>
          </li>

          <!-- Thinking block (auto-collapses once next tool/text arrives) -->
          <li v-else-if="l.activity === 'thinking'" class="entry thinking-entry">
            <Disclosure
              :open="thinkingOpen(l, i)"
              tone="muted"
              block
              @update:open="setThinkingOpen(l, i, $event)"
            >
              <template #label>
                <span class="think-head" :class="{ streaming: isThinkingStreaming(i) }">
                  <UIcon name="i-lucide-sparkles" class="size-3.5 shrink-0" aria-hidden="true" />
                  <span>{{ thinkingLabel(l, i) }}</span>
                </span>
              </template>
              <pre class="think-pre">{{ l.text }}</pre>
            </Disclosure>
          </li>

          <!-- Inline amber failover notice -->
          <li v-else-if="l.activity === 'failover'" class="entry failover-entry">
            <UIcon name="i-lucide-arrow-left-right" class="size-3.5 shrink-0" aria-hidden="true" />
            <div class="failover-body">
              <span class="failover-title">{{ failoverText(l) }}</span>
              <span v-if="l.reason" class="failover-reason">{{ l.reason }}</span>
            </div>
          </li>

          <!-- Collapsible tool card (in-place by call_id, 16 px indent for subagents) -->
          <li
            v-else-if="l.activity === 'tool'"
            class="entry tool-card"
            :class="[`st-${toolState(l)}`, { subagent: !!l.parent_call_id }]"
          >
            <div v-if="hasToolDetail(l)" class="tool-inner">
              <Disclosure
                :open="toolOpen(l, i)"
                tone="muted"
                block
                @update:open="setToolOpen(l, i, $event)"
              >
                <template #label>
                  <span class="tool-head">
                    <UIcon
                      :name="toolState(l) === 'running' ? 'i-lucide-loader-circle' : toolState(l) === 'error' ? 'i-lucide-x-circle' : 'i-lucide-check-circle-2'"
                      class="size-3.5 shrink-0 tool-ico"
                      :class="{ 'animate-spin motion-reduce:animate-none': toolState(l) === 'running' }"
                      aria-hidden="true"
                    />
                    <span class="tool-name">{{ toolTitle(l) }}</span>
                    <span v-if="toolTarget(l)" class="tool-target">{{ toolTarget(l) }}</span>
                    <UBadge
                      v-if="l.exit_code !== undefined"
                      :color="l.exit_code === 0 ? 'neutral' : 'error'"
                      variant="soft"
                      size="xs"
                      class="tabular-nums"
                    >
                      {{ t('jobs.exitCode', { code: l.exit_code }) }}
                    </UBadge>
                    <span v-if="l.duration_ms !== undefined" class="tool-dur tabular-nums">
                      {{ fmtDuration(l.duration_ms) }}
                    </span>
                  </span>
                </template>
                <pre class="tool-pre">{{ toolDetail(l) }}</pre>
              </Disclosure>
            </div>
            <div v-else class="tool-head tool-static">
              <UIcon
                :name="toolState(l) === 'running' ? 'i-lucide-loader-circle' : toolState(l) === 'error' ? 'i-lucide-x-circle' : 'i-lucide-check-circle-2'"
                class="size-3.5 shrink-0 tool-ico"
                :class="{ 'animate-spin motion-reduce:animate-none': toolState(l) === 'running' }"
                aria-hidden="true"
              />
              <span class="tool-name">{{ toolTitle(l) }}</span>
              <span v-if="toolTarget(l)" class="tool-target">{{ toolTarget(l) }}</span>
              <UBadge
                v-if="l.exit_code !== undefined"
                :color="l.exit_code === 0 ? 'neutral' : 'error'"
                variant="soft"
                size="xs"
                class="tabular-nums"
              >
                {{ t('jobs.exitCode', { code: l.exit_code }) }}
              </UBadge>
              <span v-if="l.duration_ms !== undefined" class="tool-dur tabular-nums">
                {{ fmtDuration(l.duration_ms) }}
              </span>
            </div>
          </li>

          <!-- Clickable modified file badge -->
          <li v-else-if="l.activity === 'file_changed'" class="entry file-entry">
            <RouterLink v-if="resolveFileTarget(l)" :to="resolveFileTarget(l)!" class="file-link">
              <UBadge color="neutral" variant="outline" size="xs" class="file-badge">
                <UIcon name="i-lucide-file-pen-line" class="size-3 shrink-0" aria-hidden="true" />
                <span v-if="l.action" class="file-act">{{ l.action }}</span>
                <span class="mono">{{ l.path || l.text }}</span>
              </UBadge>
            </RouterLink>
            <UBadge v-else color="neutral" variant="outline" size="xs" class="file-badge">
              <UIcon name="i-lucide-file-pen-line" class="size-3 shrink-0" aria-hidden="true" />
              <span v-if="l.action" class="file-act">{{ l.action }}</span>
              <span class="mono">{{ l.path || l.text }}</span>
            </UBadge>
          </li>

          <!-- Substep marker (non-checklist) -->
          <li v-else-if="l.activity === 'substep'" class="entry substep-entry">
            <UIcon name="i-lucide-milestone" class="size-3 shrink-0" aria-hidden="true" />
            <span>{{ l.label || l.text }}</span>
          </li>

          <!-- Legacy text / info / error rows -->
          <li v-else class="entry plain-row" :class="l.kind">
            <span class="k" aria-hidden="true">{{ l.kind === 'tool' ? '›' : l.kind === 'error' ? '!' : l.kind === 'info' ? '·' : '' }}</span>
            <span class="tx">{{ l.text }}</span>
          </li>
        </template>
      </ol>

      <UButton
        v-if="!compact && !atBottom"
        size="xs"
        variant="solid"
        color="neutral"
        icon="i-lucide-arrow-down"
        class="live-jump"
        @click="scrollToBottom(true)"
      >
        {{ t('jobs.live') }}
      </UButton>
    </div>
  </div>
</template>

<style scoped>
.job-log-wrap { display: flex; flex-direction: column; gap: 6px; }
.job-log-wrap.compact { gap: 0; }
.telemetry {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}
.tel-metrics {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 4px 10px;
  font: 11.5px/1.4 var(--mono);
  color: var(--muted);
}
.tel-item { display: inline-flex; align-items: center; gap: 4px; }
.tel-live {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  color: var(--primary);
  font-weight: 600;
}
.tel-dot {
  width: 6px;
  height: 6px;
  border-radius: 999px;
  background: var(--primary);
  animation: live-pulse 1.5s ease-in-out infinite;
}
.checklist-card {
  padding: 7px 9px;
  border: 1px solid var(--rule);
  border-radius: var(--radius-s);
  background: var(--surface);
  font-size: 12px;
}
.checklist-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  font-weight: 600;
  color: var(--ink-2);
  margin-bottom: 4px;
}
.checklist-items {
  list-style: none;
  margin: 0;
  padding: 0;
  display: grid;
  gap: 3px;
}
.checklist-items li {
  display: flex;
  align-items: center;
  gap: 6px;
  color: var(--muted);
}
.checklist-items .ck-done,
.checklist-items .ck-completed { color: var(--ok); }
.checklist-items .ck-in_progress,
.checklist-items .ck-running { color: var(--ink); font-weight: 500; }
.checklist-items .ck-failed,
.checklist-items .ck-error { color: var(--bad); }

.log-viewport { position: relative; }
.log {
  list-style: none;
  margin: 0;
  padding: 8px 10px;
  max-height: var(--job-log-max-h, 240px);
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: 5px;
  background: var(--surface-2);
  border-radius: var(--radius-s);
  font: 12px/1.5 var(--mono);
  color: var(--ink-2);
}
.log.compact {
  max-height: 96px;
  background: transparent;
  padding: 0;
  gap: 2px;
}
.empty-line { padding: 2px 0; }
.plain-row,
.compact-row { display: flex; gap: 6px; }
.k { width: 10px; flex: none; color: var(--muted); }
.tx { white-space: pre-wrap; overflow-wrap: anywhere; min-width: 0; }
.plain-row.tool,
.compact-row.tool { color: var(--muted); }
.plain-row.error,
.compact-row.error { color: var(--bad); }
.compact-row.failover { color: var(--warn); }
.plain-row.text .tx { font-family: var(--serif); font-size: 13px; color: var(--ink); }

.thinking-entry {
  padding: 2px 6px;
  border-left: 2px solid var(--rule-strong);
  background: color-mix(in srgb, var(--surface) 60%, transparent);
  border-radius: 0 var(--radius-s) var(--radius-s) 0;
}
.think-head {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font: 12px/1.3 var(--sans);
  color: var(--muted);
}
.think-head.streaming {
  color: var(--ink);
  animation: live-pulse 1.5s ease-in-out infinite;
}
.think-pre,
.tool-pre {
  margin: 0;
  padding: 6px 8px;
  max-height: 180px;
  overflow: auto;
  border-radius: var(--radius-s);
  background: var(--surface);
  border: 1px solid var(--rule);
  font: 11.5px/1.45 var(--mono);
  color: var(--ink-2);
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}

.failover-entry {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  padding: 6px 9px;
  border-radius: var(--radius-s);
  background: var(--warn-soft);
  color: var(--warn);
  font-family: var(--sans);
  font-size: 12px;
}
.failover-body { display: flex; flex-direction: column; gap: 1px; min-width: 0; }
.failover-title { font-weight: 600; }
.failover-reason { font-size: 11.5px; opacity: 0.9; overflow-wrap: anywhere; }

.tool-card {
  border: 1px solid var(--rule);
  border-radius: var(--radius-s);
  background: var(--surface);
  padding: 3px 8px;
}
.tool-card.subagent { margin-left: 16px; }
.tool-card.st-error { border-color: color-mix(in srgb, var(--bad) 45%, var(--rule)); }
.tool-head {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 6px;
  min-width: 0;
  font: 11.5px/1.35 var(--mono);
  color: var(--ink-2);
}
.tool-static { padding: 3px 0; }
.tool-card.st-running .tool-ico { color: var(--primary); }
.tool-card.st-ok .tool-ico { color: var(--ok); }
.tool-card.st-error .tool-ico { color: var(--bad); }
.tool-name { font-weight: 600; color: var(--ink); }
.tool-target { color: var(--muted); overflow-wrap: anywhere; min-width: 0; }
.tool-dur { margin-left: auto; color: var(--muted); font-size: 11px; }

.file-entry { display: flex; flex-wrap: wrap; gap: 4px; }
.file-link { text-decoration: none; }
.file-badge { max-width: 100%; overflow-wrap: anywhere; }
.file-act { color: var(--muted); font-weight: 500; }

.substep-entry {
  display: flex;
  align-items: center;
  gap: 6px;
  color: var(--muted);
  font-family: var(--sans);
  font-size: 12px;
}

.live-jump {
  position: absolute;
  right: 10px;
  bottom: 10px;
  box-shadow: var(--shadow-s);
}

@keyframes live-pulse {
  0%, 100% { opacity: 1; }
  50% { opacity: 0.45; }
}
@media (prefers-reduced-motion: reduce) {
  .tel-dot,
  .think-head.streaming { animation: none; }
}
</style>
