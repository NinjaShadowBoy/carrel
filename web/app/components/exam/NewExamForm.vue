<script setup lang="ts">
// Smart-default new exam form with one-tap presets, live time estimate,
// due-only topic filtering, and real scope shown on the primary CTA.
import { computed, reactive } from 'vue'
import { useI18n } from 'vue-i18n'
import CarrelSegmented from '~/components/ui/CarrelSegmented.vue'
import Tx from '~/components/Tx.vue'
import type { AttemptLang, ExamSummary } from '~/api/types'

const COUNT_PRESETS = [5, 8, 12, 20] as const
const TIME_PRESETS = [null, 10, 20, 45] as const

const props = defineProps<{
  summary: ExamSummary
  bilingual: boolean
  defaultLang: AttemptLang
  creating: boolean
}>()
const emit = defineEmits<{
  submit: [payload: { count: number; minutes?: number; mode: 'screen' | 'paper'; topics: string[]; lang?: AttemptLang }]
}>()

const { t } = useI18n()

const form = reactive({
  count: 8,
  minutes: null as number | null,
  mode: 'screen' as 'screen' | 'paper',
  topics: [] as string[],
  lang: props.defaultLang,
  init: false,
})

const topicsSel = computed({
  get: () => (form.init ? form.topics : props.summary.topics.map((x) => x.id)),
  set: (v: string[]) => {
    form.topics = v
    form.init = true
  },
})

const modeTab = computed<string | number>({
  get: () => form.mode,
  set: (v) => { form.mode = v as typeof form.mode },
})
const modeItems = computed(() => [
  { label: t('practice.onScreen'), value: 'screen' },
  { label: t('practice.onPaper'), value: 'paper', icon: 'i-lucide-printer' },
])
const langItems = computed(() =>
  (['fr', 'en', 'both'] as const).map((l) => ({ label: l === 'both' ? t('lang.both') : l.toUpperCase(), value: l })),
)
const langTab = computed<string | number>({
  get: () => form.lang,
  set: (v) => { form.lang = v as AttemptLang },
})

const estMinutes = computed(() => Math.max(5, Math.round((Number(form.count) || 8) * 2)))
const totalDueTopics = computed(() => props.summary.topics.filter((tp) => tp.due > 0))
const totalDueCount = computed(() => props.summary.topics.reduce((acc, tp) => acc + tp.due, 0))
const createLabel = computed(() => {
  const n = Number(form.count) || 8
  return form.minutes
    ? t('practice.createTimed', { n, min: form.minutes })
    : t('practice.createAuto', { n, min: estMinutes.value })
})

function selectDueOnly() {
  topicsSel.value = totalDueTopics.value.map((x) => x.id)
}
function toggleTopic(topicId: string, on: boolean | 'indeterminate') {
  const cur = new Set(topicsSel.value)
  if (on === true) cur.add(topicId)
  else cur.delete(topicId)
  topicsSel.value = [...cur]
}
function onSubmit() {
  if (!topicsSel.value.length) return
  emit('submit', {
    count: Number(form.count) || 8,
    minutes: Number(form.minutes) || undefined,
    mode: form.mode,
    topics: topicsSel.value,
    lang: props.bilingual ? form.lang : undefined,
  })
}
</script>

<template>
  <form class="sheet form" @submit.prevent="onSubmit">
    <div class="fields">
      <div class="field">
        <label class="label" for="exam-count">{{ $t('practice.questions') }}</label>
        <div class="preset-chips" role="group" :aria-label="$t('practice.questions')">
          <UButton
            v-for="p in COUNT_PRESETS"
            :key="p"
            type="button"
            size="xs"
            :color="form.count === p ? 'primary' : 'neutral'"
            :variant="form.count === p ? 'soft' : 'outline'"
            class="num"
            @click="form.count = p"
          >
            {{ p }}
          </UButton>
          <UInputNumber id="exam-count" v-model="form.count" :min="1" :max="40" size="xs" class="w-24" />
        </div>
      </div>
      <div class="field">
        <label class="label" for="exam-mins">{{ $t('practice.minutes') }}</label>
        <div class="preset-chips" role="group" :aria-label="$t('practice.minutes')">
          <UButton
            v-for="m in TIME_PRESETS"
            :key="m ?? 'auto'"
            type="button"
            size="xs"
            :color="form.minutes === m ? 'primary' : 'neutral'"
            :variant="form.minutes === m ? 'soft' : 'outline'"
            @click="form.minutes = m"
          >
            {{ m === null ? $t('practice.autoEst', { min: estMinutes }) : $t('practice.minShort', { n: m }) }}
          </UButton>
          <UInputNumber id="exam-mins" v-model="form.minutes" :min="1" :max="240" size="xs" class="w-24" :placeholder="$t('practice.auto')" />
        </div>
      </div>
    </div>

    <fieldset class="field">
      <legend class="label">{{ $t('practice.where') }}</legend>
      <CarrelSegmented
        :model-value="String(modeTab)"
        :items="modeItems"
        size="xs"
        :aria-label="$t('practice.where')"
        @update:model-value="modeTab = $event"
      />
    </fieldset>

    <fieldset v-if="bilingual" class="field">
      <legend class="label">{{ $t('practice.language') }}</legend>
      <CarrelSegmented
        :model-value="String(langTab)"
        :items="langItems"
        size="xs"
        :aria-label="$t('practice.language')"
        @update:model-value="langTab = $event"
      />
    </fieldset>

    <fieldset class="field">
      <div class="topic-head">
        <legend class="label">{{ $t('practice.topics') }}</legend>
        <div v-if="summary.topics.length > 1" class="topic-acts">
          <template v-if="totalDueTopics.length > 0 && totalDueTopics.length < summary.topics.length">
            <UButton type="button" size="xs" variant="link" color="primary" class="px-0" @click="selectDueOnly">
              {{ $t('practice.dueOnly', { n: totalDueCount }) }}
            </UButton>
            <span class="muted">·</span>
          </template>
          <UButton type="button" size="xs" variant="link" class="px-0" @click="topicsSel = summary.topics.map((x) => x.id)">
            {{ $t('ux.selectAll') }}
          </UButton>
          <span class="muted">·</span>
          <UButton type="button" size="xs" variant="link" class="px-0" @click="topicsSel = []">
            {{ $t('ux.selectNone') }}
          </UButton>
        </div>
      </div>
      <div class="checks col">
        <UCheckbox
          v-for="tp in summary.topics"
          :key="tp.id"
          :model-value="topicsSel.includes(tp.id)"
          @update:model-value="toggleTopic(tp.id, $event)"
        >
          <template #label>
            <span class="tp-label">
              <Tx :t="tp.title" />
              <span v-if="tp.due > 0" class="tp-due num">{{ $t('practice.topicDue', { n: tp.due }) }}</span>
            </span>
          </template>
        </UCheckbox>
      </div>
    </fieldset>

    <p v-if="!topicsSel.length" class="small text-error m-0" role="status">{{ $t('practice.pickTopicHint') }}</p>
    <p v-else class="small muted m-0">{{ $t('practice.selectionNote') }}</p>
    <UButton type="submit" size="md" color="primary" variant="solid" :loading="creating" :disabled="!topicsSel.length">
      {{ createLabel }}
    </UButton>
  </form>
</template>

<style scoped>
.form { display: grid; gap: 14px; padding: 20px 22px; border-radius: 12px; }
.fields { display: grid; gap: 14px; }
.fields .field { min-width: 0; margin: 0; }
.preset-chips { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; }
.topic-head { display: flex; align-items: center; justify-content: space-between; gap: 8px; flex-wrap: wrap; margin-bottom: 6px; }
.topic-head .label { margin: 0; }
.topic-acts { display: inline-flex; align-items: center; gap: 6px; font-size: var(--fs-xs); }
.tp-label { display: inline-flex; align-items: center; gap: 8px; flex-wrap: wrap; }
.tp-due { font-size: var(--fs-xs); font-weight: 600; color: var(--primary); padding: 1px 7px; border-radius: 999px; background: var(--primary-soft); }
fieldset.field { border: 0; padding: 0; margin: 0; }
.checks.col { flex-direction: column; gap: 8px; }
@media (max-width: 480px) { .form { padding: 16px; } }
</style>
