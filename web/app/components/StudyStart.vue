<script setup lang="ts">
import { computed } from 'vue'
import type { CourseCard } from '~/api/types'
import { app } from '~/stores/app'
import { library } from '~/stores/library'
import { accentStyle } from '~/lib/color'
import { fmtNumber, fmtPct } from '~/lib/format'
// #slice rewards
import ButlerSpot from './ButlerSpot.vue'
import { useButlerVisible } from '~/lib/rewards/butler/visible'
import { useJobsStore } from '~/stores/jobs'
import DailyGoal from './rewards/DailyGoal.vue'
// #end rewards
import Tx from './Tx.vue'

const props = defineProps<{ topDueCourse: CourseCard | null; reviewing: boolean }>()
defineEmits<{ review: [] }>()
// #slice rewards
const showButler = useButlerVisible()
const jobsStore = useJobsStore()
// At his desk he works on whatever Carrel is working on.
const running = computed(() => jobsStore.activeJobs.find((j) => j.status === 'running')?.type)
// #end rewards
const studyCourse = computed(() =>
  props.topDueCourse ??
  library.cards.find((c) => c.next_lesson?.status === 'reading') ??
  library.cards.find((c) => c.next_lesson?.status === 'ready'),
)
const totalDue = computed(() => library.cards.reduce((s, c) => s + (c.stats?.due ?? 0), 0))
const avgProgress = computed(() => {
  if (!library.cards.length) return 0
  const sum = library.cards.reduce((s, c) => s + (c.stats?.mastery ?? 0), 0)
  return sum / library.cards.length
})
const bestExam = computed(() => {
  const scored = library.cards.filter((c) => c.stats?.last_score != null)
  if (!scored.length) return null
  const top = [...scored].sort((a, b) => (b.stats.last_score ?? 0) - (a.stats.last_score ?? 0))[0]!
  return { score: top.stats.last_score!, label: top.short || top.id }
})
</script>

<template>
  <section class="summary-bar" :aria-label="$t('dashboard.kpiLabel')">
    <div v-if="studyCourse" class="study-start accent-scope" :style="accentStyle(studyCourse.color)">
      <!-- #slice rewards -->
      <div v-if="showButler" class="study-companion study-window">
        <ButlerSpot :act="reviewing ? 'plan' : 'greet'" :job="running" />
      </div>
      <!-- #end rewards -->
      <div class="study-copy">
        <h2 class="study-title">
          <template v-if="topDueCourse">{{ studyCourse.title }}</template>
          <Tx v-else-if="studyCourse.next_lesson" :t="studyCourse.next_lesson.title" :lang="app.info?.settings.ui_lang" no-tag />
        </h2>
        <p class="study-caption">{{ topDueCourse ? $t('dashboard.quickReview') : studyCourse.title }}</p>
        <UButton
          v-if="topDueCourse"
          class="study-action" color="primary" variant="solid" size="md"
          trailing-icon="i-lucide-arrow-right"
          :loading="reviewing"
          aria-keyshortcuts="r"
          @click="$emit('review')"
        >
          {{ $t('dashboard.reviewNow') }}
        </UButton>
        <UButton
          v-else-if="studyCourse.next_lesson"
          class="study-action" color="primary" variant="solid" size="md"
          trailing-icon="i-lucide-arrow-right"
          :to="{ name: 'lesson', params: { id: studyCourse.id, lid: studyCourse.next_lesson.id } }"
        >
          {{ $t(studyCourse.next_lesson.status === 'reading' ? 'dashboard.resumeLesson' : 'dashboard.openLesson') }}
        </UButton>
      </div>
    </div>
    <div class="summary-stats">
      <div class="summary-item" :class="{ 'is-hot': totalDue > 0 }">
        <strong class="summary-val num">{{ fmtNumber(totalDue) }}</strong>
        <span class="summary-lbl">{{ $t('dashboard.dueToday', totalDue) }}</span>
      </div>
      <div class="summary-item">
        <strong class="summary-val num">{{ fmtPct(avgProgress) }}</strong>
        <span class="summary-lbl">{{ $t('dashboard.avgProgress') }}</span>
      </div>
      <div class="summary-item">
        <strong class="summary-val num">
          <template v-if="bestExam">{{ fmtNumber(bestExam.score, 1) }}<span class="summary-sub">/20</span></template>
          <span v-else class="summary-sub">—</span>
        </strong>
        <span class="summary-lbl">
          {{ $t('dashboard.lastExamScore') }}<template v-if="bestExam"> · {{ bestExam.label }}</template>
        </span>
      </div>
    </div>
    <!-- #slice rewards -->
    <DailyGoal />
    <!-- #end rewards -->
  </section>
</template>

<style scoped>
.summary-bar {
  container: overview / inline-size;
  display: flex;
  flex-wrap: wrap;
  margin-bottom: 26px;
  border: 1px solid var(--rule);
  border-radius: var(--radius-xl);
  background: var(--surface);
  box-shadow: var(--shadow-s);
}
.study-start {
  display: flex;
  align-items: center;
  flex: 1 1 55%;
  min-width: 0;
  gap: clamp(14px, 2cqi, 24px);
  padding: 24px;
  border-radius: inherit;
  background: linear-gradient(105deg, var(--primary-soft), transparent 88%);
}
/* #slice rewards */
.study-companion { width: clamp(136px, 19cqi, 202px); }
/* #end rewards */
.study-copy { min-width: 0; overflow-wrap: anywhere; }
.study-caption { margin: 6px 0 16px; color: var(--ink-2); font: 500 var(--fs-sm)/1.3 var(--sans); }
.study-title {
  margin: 0;
  color: var(--ink);
  font: 650 clamp(1.35rem, 2.8cqi, 1.9rem)/1.12 var(--serif);
  letter-spacing: -0.025em;
}
.study-action { min-height: 40px; padding-inline: 18px; max-width: 100%; white-space: normal; }
.summary-stats {
  display: grid;
  grid-template-columns: 1fr 1fr 1.4fr;
  align-self: center;
  flex: 1 1 38%;
  padding: 18px 8px;
}
.summary-item {
  display: flex;
  flex-direction: column;
  align-items: center;
  text-align: center;
  gap: 6px;
  padding: 0 8px;
  overflow-wrap: anywhere;
}
.summary-item + .summary-item { border-left: 1px solid var(--rule); }
.summary-item.is-hot .summary-val { color: var(--primary); }
.summary-val { font: 650 clamp(1.05rem, 2.3cqi, 1.4rem)/1.1 var(--sans); color: var(--ink); }
.summary-sub { font-size: var(--fs-sm); font-weight: 500; color: var(--muted); }
.summary-lbl { font-size: var(--fs-xs); color: var(--muted); }
@container overview (max-width: 750px) {
  .study-start { flex-basis: 100%; border-bottom: 1px solid var(--rule); border-radius: var(--radius-xl) var(--radius-xl) 0 0; }
  .summary-stats { padding: 14px 0; }
}
@container overview (max-width: 450px) {
  .study-start { gap: 10px; padding: 18px 12px; }
  /* #slice rewards */
  .study-companion { width: min(34cqi, 126px); }
  /* #end rewards */
  .study-title { font-size: 1.16rem; }
  .study-caption { margin: 4px 0 10px; }
  .study-action { min-height: 44px; }
  .summary-item { padding: 0 4px; }
}
</style>
