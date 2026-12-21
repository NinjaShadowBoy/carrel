<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from '@ui-sdk/vue/collapsible'
import type { ExecResult } from '../../api/types'

const props = withDefaults(
  defineProps<{
    result: ExecResult
    title?: string
    defaultOpen?: boolean
  }>(),
  {
    title: undefined,
    defaultOpen: true,
  },
)

const { t } = useI18n()
const open = ref(props.defaultOpen)
watch(
  () => props.result,
  () => {
    if (props.defaultOpen) open.value = true
  },
)

const passedCount = computed(() => props.result.cases.filter((c) => c.passed).length)
const totalCount = computed(() => props.result.cases.length)
const allPassed = computed(
  () => props.result.status === 'ok' && totalCount.value > 0 && passedCount.value === totalCount.value,
)

type BadgeColor = 'success' | 'warning' | 'error' | 'neutral'
const statusMeta = computed<{ color: BadgeColor; label: string }>(() => {
  switch (props.result.status) {
    case 'ok':
      return {
        color: allPassed.value ? 'success' : totalCount.value > 0 ? 'warning' : 'neutral',
        label: totalCount.value > 0 ? t('exam.sandbox.passedOf', { passed: passedCount.value, total: totalCount.value }) : t('exam.sandbox.passed'),
      }
    case 'compile_error':
      return { color: 'error', label: t('exam.sandbox.compileError') }
    case 'timeout':
      return { color: 'warning', label: t('exam.sandbox.timeout') }
    case 'runtime_error':
      return { color: 'error', label: t('exam.sandbox.runtimeError') }
    case 'unavailable':
      return { color: 'neutral', label: t('exam.sandbox.unavailable') }
  }
})
</script>

<template>
  <div v-if="result.status === 'unavailable'" class="exec-unavail" role="status">
    <div class="exec-unavail-head">
      <UIcon name="i-lucide-box" class="size-4 shrink-0" aria-hidden="true" />
      <span class="exec-unavail-title">{{ $t('exam.sandbox.unavailable') }}</span>
      <UBadge v-if="result.preset" color="neutral" variant="outline" size="xs" class="mono">
        {{ result.preset }}
      </UBadge>
      <UButton to="/settings#sec-sandbox" size="xs" variant="link" class="ml-auto p-0">
        {{ $t('exam.sandbox.configureLink') }}
      </UButton>
    </div>
    <pre v-if="result.compile_stderr" class="exec-pre exec-unavail-detail">{{ result.compile_stderr }}</pre>
  </div>

  <Collapsible v-else :open="open" class="exec-panel" @open-change="open = $event">
    <CollapsibleTrigger class="exec-trigger">
      <span class="exec-head-left">
        <UIcon name="i-lucide-terminal" class="size-4 shrink-0 exec-ico" aria-hidden="true" />
        <span class="exec-title">{{ title || $t('exam.sandbox.resultsTitle') }}</span>
        <UBadge v-if="result.preset" color="neutral" variant="outline" size="xs" class="mono">
          {{ result.preset }}
        </UBadge>
        <UBadge :color="statusMeta.color" variant="soft" size="xs">
          {{ statusMeta.label }}
        </UBadge>
        <UBadge v-if="result.status !== 'ok' && totalCount > 0" color="neutral" variant="soft" size="xs" class="num">
          {{ $t('exam.sandbox.passedOf', { passed: passedCount, total: totalCount }) }}
        </UBadge>
      </span>
      <span class="exec-head-right">
        <span class="exec-dur num mono">{{ $t('exam.sandbox.duration', { ms: result.duration_ms }) }}</span>
        <UIcon name="i-lucide-chevron-down" class="exec-chev size-4 shrink-0" aria-hidden="true" />
      </span>
    </CollapsibleTrigger>

    <CollapsiblePanel class="exec-body">
      <div v-if="result.compile_stderr" class="exec-err-block">
        <span class="exec-sub-label">{{ $t('exam.sandbox.compileError') }}</span>
        <pre class="exec-pre exec-stderr">{{ result.compile_stderr }}</pre>
      </div>

      <ul v-if="result.cases.length" class="exec-cases">
        <li
          v-for="(tc, idx) in result.cases"
          :key="`${tc.name}-${idx}`"
          class="exec-case"
          :class="tc.passed ? 'ok' : 'bad'"
        >
          <div class="exec-case-head">
            <UBadge :color="tc.passed ? 'success' : 'error'" variant="soft" size="xs">
              {{ tc.passed ? $t('exam.sandbox.passed') : $t('exam.sandbox.failed') }}
            </UBadge>
            <span class="exec-case-name mono">{{ tc.name }}</span>
          </div>

          <div v-if="tc.expected !== undefined || tc.actual !== undefined" class="exec-diff">
            <div v-if="tc.expected !== undefined" class="exec-diff-col">
              <span class="exec-sub-label">{{ $t('exam.sandbox.expected') }}</span>
              <pre class="exec-pre">{{ tc.expected }}</pre>
            </div>
            <div v-if="tc.actual !== undefined" class="exec-diff-col">
              <span class="exec-sub-label">{{ $t('exam.sandbox.actual') }}</span>
              <pre class="exec-pre">{{ tc.actual }}</pre>
            </div>
          </div>

          <div v-if="tc.stderr" class="exec-case-stderr">
            <span class="exec-sub-label">{{ $t('exam.sandbox.stderr') }}</span>
            <pre class="exec-pre exec-stderr">{{ tc.stderr }}</pre>
          </div>
        </li>
      </ul>

      <p v-else-if="!result.compile_stderr" class="exec-empty small muted">
        {{ $t('exam.sandbox.noCases') }}
      </p>
    </CollapsiblePanel>
  </Collapsible>
</template>

<style scoped>
.exec-unavail {
  margin-top: 8px;
  padding: 10px 12px;
  border: 1px solid var(--rule);
  border-radius: var(--radius);
  background: var(--surface-2);
  color: var(--muted);
  font: 500 var(--fs-sm)/1.4 var(--sans);
}
.exec-unavail-head {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
}
.exec-unavail-title {
  color: var(--ink-2);
}
.exec-unavail-detail {
  margin-top: 8px;
}
.exec-panel {
  margin-top: 8px;
  border: 1px solid var(--rule);
  border-radius: var(--radius);
  background: var(--surface);
  overflow: hidden;
}
.exec-trigger {
  width: 100%;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  flex-wrap: wrap;
  padding: 8px 12px;
  border: 0;
  background: var(--surface-2);
  color: var(--ink);
  font: 600 var(--fs-sm)/1.3 var(--sans);
  cursor: pointer;
  text-align: left;
  transition: background-color var(--t-fast);
}
.exec-trigger:hover {
  background: var(--surface-3);
}
.exec-head-left {
  display: inline-flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 6px;
  min-width: 0;
}
.exec-head-right {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  margin-left: auto;
}
.exec-ico {
  color: var(--muted);
}
.exec-title {
  color: var(--ink);
}
.exec-dur {
  color: var(--muted);
  font-size: var(--fs-xs);
  font-weight: 500;
}
.exec-chev {
  color: var(--muted);
  transition: transform var(--t) var(--ease);
}
.exec-trigger[data-open] .exec-chev {
  transform: rotate(180deg);
}
.exec-body {
  padding: 10px 12px;
  border-top: 1px solid var(--rule);
  display: grid;
  gap: 10px;
}
.exec-err-block,
.exec-case-stderr {
  display: grid;
  gap: 4px;
}
.exec-sub-label {
  display: block;
  font: 600 var(--fs-xs)/1.3 var(--sans);
  color: var(--muted);
}
.exec-pre {
  margin: 0;
  padding: 6px 8px;
  border: 1px solid var(--rule);
  border-radius: var(--radius-s);
  background: var(--surface-2);
  color: var(--ink);
  font: 400 var(--fs-xs)/1.5 var(--mono);
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  overflow-x: auto;
}
.exec-stderr {
  border-color: color-mix(in srgb, var(--bad) 40%, var(--rule));
  background: var(--bad-soft);
  color: var(--bad);
}
.exec-cases {
  list-style: none;
  margin: 0;
  padding: 0;
  display: grid;
  gap: 8px;
}
.exec-case {
  padding: 8px 10px;
  border: 1px solid var(--rule);
  border-radius: var(--radius-s);
  background: var(--surface);
  display: grid;
  gap: 6px;
}
.exec-case.ok {
  border-color: color-mix(in srgb, var(--ok) 45%, var(--rule));
  background: color-mix(in srgb, var(--ok-soft) 55%, var(--surface));
}
.exec-case.bad {
  border-color: color-mix(in srgb, var(--bad) 45%, var(--rule));
  background: color-mix(in srgb, var(--bad-soft) 55%, var(--surface));
}
.exec-case-head {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
}
.exec-case-name {
  font-size: var(--fs-xs);
  font-weight: 600;
  color: var(--ink);
}
.exec-diff {
  display: grid;
  gap: 8px;
  grid-template-columns: repeat(auto-fit, minmax(min(100%, 180px), 1fr));
}
.exec-diff-col {
  display: grid;
  gap: 3px;
  min-width: 0;
}
.exec-empty {
  margin: 0;
}
@media (prefers-reduced-motion: reduce) {
  .exec-chev {
    transition: none;
  }
}
</style>
