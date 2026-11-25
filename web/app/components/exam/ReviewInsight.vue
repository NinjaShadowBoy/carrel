<script setup lang="ts">
// The review queue at a glance: what is due, then how the bank's concepts
// spread over the spaced-repetition boxes. Card structure ported from
// Beautiful UI's InsightCards (MIT, beautifului.dev): a header with a pill,
// one sentence, and an inset chart panel.
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import type { ExamSummary } from '../../api/types'

const props = defineProps<{ summary: ExamSummary }>()
const { t } = useI18n()

const confident = computed(() => props.summary.concepts.filter((c) => c.confident_error).length)
// column 0: never tested; then boxes 0..5
const cols = computed(() => {
  const cs = props.summary.concepts
  const counts = [cs.filter((c) => c.box == null).length, ...[0, 1, 2, 3, 4, 5].map((b) => cs.filter((c) => c.box === b).length)]
  const max = Math.max(4, ...counts)
  return counts.map((n, i) => ({
    n,
    label: i === 0 ? t('practice.insight.newBox') : String(i - 1),
    h: n ? Math.max(10, Math.round((n / max) * 100)) : 0,
    // stronger as the box rises; never-tested stays neutral
    tone: i === 0 ? 'bg-accented' : '',
    opacity: i === 0 ? 1 : 0.35 + (0.65 * (i - 1)) / 5,
  }))
})
const chartLabel = computed(() =>
  t('practice.insight.chartLabel', { list: cols.value.map((c) => `${c.label}: ${c.n}`).join(', ') }),
)
</script>

<template>
  <section class="rounded-[12px] bg-default p-3 ring ring-default" aria-labelledby="review-insight-h">
    <div class="flex items-center justify-between gap-3">
      <h2 id="review-insight-h" class="m-0 flex items-center gap-1.5 text-[13px] font-medium text-highlighted">
        <span class="size-2 rounded-full bg-primary" aria-hidden="true"></span>{{ t('practice.insight.title') }}
      </h2>
      <span
        class="rounded-full px-2 py-0.5 text-[11.5px] font-medium tabular-nums"
        :class="summary.due ? 'bg-primary/10 text-primary' : 'bg-muted text-toned'"
      >{{ t('practice.insight.dueToday', summary.due) }}</span>
    </div>

    <p class="mt-1.5 mb-0 text-[13px] leading-relaxed text-toned">
      {{ t('practice.insight.sentence', { total: summary.total }) }}
      <template v-if="summary.new">{{ ' ' + t('practice.insight.never', summary.new) }}</template>
      <template v-if="confident">{{ ' ' }}<span class="font-medium text-error">{{ t('practice.insight.confident', confident) }}</span></template>
    </p>

    <div class="mt-2.5 overflow-hidden rounded-[8px] bg-muted/50 ring ring-default">
      <div class="flex items-center justify-between border-b border-default px-2.5 py-1.5">
        <span class="text-[11.5px] text-muted">{{ t('practice.insight.byBox') }}</span>
        <span class="text-[11.5px] text-dimmed">{{ t('practice.insight.boxHint') }}</span>
      </div>
      <div class="grid grid-cols-7 gap-2 px-3 pt-3 pb-2" role="img" :aria-label="chartLabel">
        <div v-for="(c, i) in cols" :key="i" class="flex flex-col items-center gap-1" :title="`${c.label}: ${c.n}`">
          <div class="flex h-[76px] w-full items-end justify-center border-b border-default pb-px">
            <div
              v-if="c.n > 0"
              class="w-full max-w-14 rounded-t-[4px] transition-[height] duration-300 ease-out"
              :class="c.tone || 'bg-primary'"
              :style="{ height: c.h + '%', opacity: c.opacity }"
            ></div>
          </div>
          <span class="text-[12px] font-medium tabular-nums" :class="c.n > 0 ? 'text-highlighted' : 'text-dimmed'">{{ c.n }}</span>
          <span class="text-[11px] text-dimmed">{{ c.label }}</span>
        </div>
      </div>
    </div>
  </section>
</template>
