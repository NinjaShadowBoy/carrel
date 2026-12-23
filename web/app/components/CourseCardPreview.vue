<script setup lang="ts">
// Faithful preview matching the real library course card in `pages/index.vue`.
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import CourseIcon from './CourseIcon.vue'
import { accentStyle } from '~/lib/color'
import { daysUntilDate } from '~/lib/courseForm'
import { fmtNumber, fmtPct } from '~/lib/format'
import type { Lang } from '~/api/types'

const props = defineProps<{
  title: string
  short?: string
  color: string
  icon?: string
  languages: Lang[]
  restricted?: boolean
  examDate?: string
}>()

const { t } = useI18n()
const displayTitle = computed(() => props.title.trim() || t('wizard.identity.namePh'))
const langLabel = computed(() => props.languages.map((l) => l.toUpperCase()).join('/'))
const examDays = computed(() => (props.examDate ? daysUntilDate(props.examDate) : null))
</script>

<template>
  <div class="course-card-pv accent-scope" :style="accentStyle(color)" aria-hidden="true">
    <div class="card-main">
      <div class="top">
        <span class="card-icon-wrap">
          <CourseIcon :course="{ title: displayTitle, short, icon }" :size="38" />
        </span>
        <div class="titles">
          <p class="title">{{ displayTitle }}</p>
          <p class="subline">
            <template v-if="short">{{ short }} · </template>{{ langLabel }}
          </p>
        </div>
        <div class="mastery-chip">
          <span class="mastery-label">{{ $t('home.mastery') }}</span>
          <span class="mastery-val num">{{ fmtPct(0) }}</span>
          <span class="mastery-track">
            <span class="mastery-fill" style="width: 0%"></span>
          </span>
        </div>
      </div>

      <dl class="facts">
        <div>
          <dt>{{ $t('home.due') }}</dt>
          <dd class="num">{{ fmtNumber(0) }}</dd>
        </div>
        <div>
          <dt>{{ $t('home.lessons') }}</dt>
          <dd class="num">
            {{ fmtNumber(0) }}<span class="muted">/{{ fmtNumber(0) }}</span>
          </dd>
        </div>
        <div>
          <dt>{{ $t('home.lastScore') }}</dt>
          <dd class="num"><span class="muted">—</span></dd>
        </div>
      </dl>

      <div class="foot">
        <span class="small muted">{{ $t('home.notPlanned') }}</span>
        <p v-if="restricted || (examDays !== null && examDays >= 0)" class="meta-line">
          <span v-if="examDays !== null && examDays >= 0" :class="{ 'meta-warn': examDays <= 14 }">
            {{ $t('home.examIn', examDays) }}
          </span>
          <span v-if="restricted">{{ $t('home.restricted') }}</span>
        </p>
      </div>
    </div>
  </div>
</template>

<style scoped>
/* Mirror `pages/index.vue` `.course-card` geometry, spacing, and typography 1:1. */
.course-card-pv {
  position: relative;
  display: flex;
  overflow: hidden;
  max-width: 360px;
  width: 100%;
  background: var(--surface);
  border: 1px solid var(--rule);
  border-radius: var(--radius-xl);
}
.card-main {
  flex: 1;
  min-width: 0;
  padding: 18px;
  display: flex;
  flex-direction: column;
  gap: 18px;
}
.top { display: flex; gap: 11px; justify-content: space-between; align-items: flex-start; min-height: 40px; flex-wrap: wrap; }
.card-icon-wrap { display: inline-flex; flex: none; }
.titles { min-width: 0; flex: 1; }
.title { margin: 0; font-family: var(--sans); font-size: 1rem; font-weight: 620; line-height: 1.3; letter-spacing: -0.015em; color: var(--ink); overflow-wrap: anywhere; }
.subline { margin: 2px 0 0; font: 500 var(--fs-xs)/1.3 var(--sans); color: var(--muted); }
.mastery-chip { display: grid; grid-template-columns: auto 1fr auto; align-items: center; gap: 10px; width: 100%; font: 500 var(--fs-xs)/1.3 var(--sans); color: var(--muted); }
.mastery-val { font: 600 var(--fs-xs)/1 var(--sans); color: var(--ink); }
.mastery-track { grid-column: 2; grid-row: 1; height: 5px; border-radius: 999px; background: var(--surface-3); overflow: hidden; }
.mastery-fill { display: block; height: 100%; border-radius: 999px; background: var(--course-deco); }
.facts { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 8px; margin: 0; }
.facts dt { font: 500 var(--fs-xs)/1.25 var(--sans); color: var(--muted); }
.facts dd { margin: 5px 0 0; font: 600 1rem/1.2 var(--sans); color: var(--ink); }
.foot { display: flex; flex-direction: column; gap: 6px; padding-top: 14px; border-top: 1px solid var(--rule); }
.meta-line { margin: 0; display: flex; flex-wrap: wrap; align-items: center; gap: 4px 10px; font: 500 var(--fs-xs)/1.35 var(--sans); color: var(--muted); }
.meta-line > span:not(:last-child)::after { content: "·"; margin-left: 10px; color: var(--faint); }
.meta-warn { color: var(--warn); }
</style>
