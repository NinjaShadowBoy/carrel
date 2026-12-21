<script setup lang="ts">
definePageMeta({ name: 'new-course' })
import { computed, onMounted, reactive, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import Icon from '~/components/Icon.vue'
import CourseIcon from '~/components/CourseIcon.vue'
import IconGlyph from '~/components/IconGlyph.vue'
import ColorSwatchPicker from '~/components/ColorSwatchPicker.vue'
import CarrelSegmented from '~/components/ui/CarrelSegmented.vue'
import PolishButton from '~/components/ui/PolishButton.vue'
import { ICON_CHOICES, pickColor, suggestIcon } from '~/lib/courseIcon'
import { api } from '~/api/client'
import type { CourseCandidate, Lang, NewCourse } from '~/api/types'
import { accentStyle, applyAccent, parseHex } from '~/lib/color'
import { buildLangItems, buildModeItems, parseMaterialGlobs, resolveLanguages, suggestShortCode, type LangChoice } from '~/lib/courseForm'
import { library, loadCourses, rememberCourse } from '~/stores/library'
import { loadJobs } from '~/stores/jobs'
import { reportError } from '~/stores/toasts'
import { app } from '~/stores/app'

const { t } = useI18n()
const router = useRouter()

const candidates = ref<CourseCandidate[]>([])
const loadingCands = ref(true)
const step = ref(0)
const busy = ref(false)
const stepEl = ref<HTMLElement | null>(null)

const f = reactive({
  folderKind: 'existing' as 'existing' | 'new',
  folder: '',
  newFolder: '',
  title: '',
  short: '',
  color: pickColor(library.cards.map((c) => c.color)),
  icon: '',
  langs: ((app.info?.settings.ui_lang ?? 'en') as LangChoice),
  primary: (app.info?.settings.ui_lang ?? 'en') as Lang,
  mode: 'materials' as NewCourse['mode'],
  materials: '',
  level: '',
  examDate: '',
  why: '',
  goal: '',
  constraints: '',
  planNow: true,
})

onMounted(async () => {
  // opened directly: the course list (and so the free colour) is not loaded yet
  if (!library.cards.length) {
    const first = f.color
    void loadCourses().then(() => {
      if (f.color === first) f.color = pickColor(library.cards.map((c) => c.color))
    })
  }
  try {
    candidates.value = await api.candidates()
    if (!candidates.value.length) {
      f.folderKind = 'new'
    } else if (!f.folder) {
      // Smart default: pre-select the first available non-restricted folder.
      const preferred = candidates.value.find((c) => !c.restricted && c.has_files)
        ?? candidates.value.find((c) => !c.restricted)
        ?? candidates.value[0]
      if (preferred) f.folder = preferred.folder
    }
  } catch (e) {
    reportError(e)
    f.folderKind = 'new'
  } finally {
    loadingCands.value = false
  }
})

const folderName = computed(() => (f.folderKind === 'existing' ? f.folder : f.newFolder.trim()))
const folderInvalid = computed(() => Boolean(folderName.value) && /[\\/:*?"<>|]/.test(folderName.value))
const shortPlaceholder = computed(() => suggestShortCode(f.title || folderName.value) || t('wizard.identity.shortPh'))
const candidate = computed(() => candidates.value.find((c) => c.folder === f.folder))
const restricted = computed(() => f.folderKind === 'existing' && !!candidate.value?.restricted)
const isNewEmpty = computed(() => f.folderKind === 'new' || (candidate.value && !candidate.value.has_files))

// sensible defaults as the learner goes
watch(folderName, (n, old) => {
  if (!f.title || f.title === old) f.title = n
})
watch(isNewEmpty, (empty) => {
  if (empty && f.mode === 'materials') f.mode = 'sources'
})
watch(
  () => f.langs,
  (l) => {
    if (l !== 'both') f.primary = l
  },
)
watch(
  () => f.color,
  (c) => applyAccent(parseHex(c) ? c : null),
  { immediate: true },
)

const languages = computed<Lang[]>(() => resolveLanguages(f.langs, f.primary))

const folderKindItems = computed(() => [
  {
    label: t('wizard.folder.existing'),
    description: candidates.value.length ? t('wizard.folder.existingHint', candidates.value.length) : t('wizard.folder.noneFound'),
    value: 'existing',
    disabled: !candidates.value.length,
  },
  { label: t('wizard.folder.new'), description: t('wizard.folder.newHint'), value: 'new' },
])
const langItems = computed(() => buildLangItems(t))
const primaryItems = computed(() => (['fr', 'en'] as const).map((l) => ({ label: t(`lang.${l}`), value: l })))
const modeItems = computed(() => buildModeItems(t))
const AUTO_ICON = '__carrel_auto__'
const iconItems = computed(() => {
  const auto = suggestIcon(f.title || folderName.value, f.short)
  return [
    { label: t('courseIcon.auto'), value: AUTO_ICON, icon: `i-lucide-${auto}` },
    ...ICON_CHOICES.map((name) => ({
      label: t(`courseIcon.subjects.${name}`),
      value: name,
      icon: `i-lucide-${name}`,
    })),
  ]
})

const steps = computed(() => [
  { k: 'folder', label: t('wizard.steps.folder'), ok: !!folderName.value && !folderInvalid.value },
  { k: 'identity', label: t('wizard.steps.identity'), ok: !!f.title.trim() && !!parseHex(f.color) },
  { k: 'language', label: t('wizard.steps.language'), ok: true },
  { k: 'sources', label: t('wizard.steps.sources'), ok: true },
  // optional: left empty, the planning job drafts it from the course files
  { k: 'mission', label: t('wizard.steps.mission'), ok: true },
  { k: 'review', label: t('wizard.steps.review'), ok: true },
])
// Goal gradient / endowed progress: count pre-configured defaults (colour, language, sources) immediately.
const readyCount = computed(() => {
  let done = 3 // colour, language, and source mode start with valid smart defaults
  if (folderName.value && !folderInvalid.value) done++
  if (f.title.trim() && parseHex(f.color)) done++
  if (f.why.trim() || f.goal.trim()) done++
  return done
})
const readyPct = computed(() => Math.round((readyCount.value / 6) * 100))
const MISSION_PRESETS = ['exam', 'mastery', 'project'] as const
function applyMissionPreset(key: (typeof MISSION_PRESETS)[number]) {
  f.why = t(`wizard.mission.presets.${key}.why`)
  f.goal = t(`wizard.mission.presets.${key}.goal`)
}
const canNext = computed(() => steps.value[step.value].ok)
// UStepper items: a later step opens once every step before it is valid
const stepItems = computed(() =>
  steps.value.map((s, i) => ({ title: s.label, value: i, disabled: i > step.value && !steps.value.slice(0, i).every((x) => x.ok) })),
)
const candItems = computed(() => candidates.value.map((c) => ({ value: c.folder, label: c.folder, c })))

function go(i: number) {
  if (i > step.value && !steps.value.slice(0, i).every((s) => s.ok)) return
  step.value = i
  requestAnimationFrame(() => stepEl.value?.querySelector<HTMLElement>('input, textarea, select, button')?.focus())
}

const LEVELS = computed(() => [t('wizard.levels.school'), t('wizard.levels.bachelor'), t('wizard.levels.master'), t('wizard.levels.self'), t('wizard.levels.pro')])

async function create() {
  busy.value = true
  const body: NewCourse = {
    folder: folderName.value,
    title: f.title.trim(),
    short: f.short.trim() || undefined,
    color: f.color,
    icon: f.icon || undefined,
    languages: languages.value,
    primary_language: f.primary,
    mode: f.mode,
    materials: f.mode === 'sources' ? [] : parseMaterialGlobs(f.materials),
    level: f.level.trim() || undefined,
    exam_date: f.examDate || undefined,
    mission: { why: f.why.trim(), goal: f.goal.trim(), constraints: f.constraints.trim() },
    plan_now: f.planNow,
  }
  try {
    const c = await api.createCourse(body)
    rememberCourse(c)
    void loadCourses()
    void loadJobs()
    await router.push({ name: 'learn', params: { id: c.id } })
  } catch (e) {
    reportError(e, t('wizard.createFailed'))
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <div class="page mid wizard">
    <header class="w-head">
      <UButton to="/" variant="ghost" size="xs" icon="i-lucide-arrow-left" class="back">{{ $t('common.back') }}</UButton>
      <div class="w-head-row">
        <h1>{{ $t('wizard.title') }}</h1>
        <span class="ready-pill num">{{ $t('wizard.progressReady', { done: readyCount, total: 6 }) }}</span>
      </div>
      <div class="ready-track" aria-hidden="true">
        <span class="ready-fill" :style="{ width: `${readyPct}%` }" />
      </div>
    </header>

    <UStepper
      :model-value="step"
      :items="stepItems"
      :linear="false"
      size="xs"
      class="stepper"
      :aria-label="$t('wizard.progress')"
      :ui="{ trigger: 'num', wrapper: 'max-sm:hidden max-sm:group-data-[state=active]:block' }"
      @update:model-value="(v: string | number | undefined) => go(Number(v))"
    />

    <!-- Enter on the first step creates the course at once (the quick path). -->
    <form class="sheet panel" @submit.prevent="step === 0 || step === steps.length - 1 ? canNext && create() : canNext && go(step + 1)">
      <Transition name="fade" mode="out-in">
      <div :key="step" ref="stepEl" class="step">
        <!-- 1. folder -->
        <template v-if="step === 0">
          <h2>{{ $t('wizard.folder.title') }}</h2>
          <p class="muted">{{ $t('wizard.folder.intro') }}</p>
          <URadioGroup v-model="f.folderKind" variant="card" :items="folderKindItems" class="kind-group" :ui="{ fieldset: 'grid gap-2.5 sm:grid-cols-2' }" />
          <div v-if="f.folderKind === 'existing'" class="cands">
            <p v-if="loadingCands" class="muted small">{{ $t('common.loading') }}</p>
            <URadioGroup v-model="f.folder" variant="table" :items="candItems" :legend="$t('wizard.folder.pick')" :ui="{ legend: 'label', label: 'flex items-center gap-2.5' }">
              <template #label="{ item }">
                <Icon name="folder" />
                <span class="cn">{{ item.label }}</span>
                <UBadge v-if="!item.c.has_files" color="neutral">{{ $t('wizard.folder.empty') }}</UBadge>
                <UBadge v-if="item.c.restricted" color="warning">{{ $t('wizard.folder.restricted') }}</UBadge>
              </template>
            </URadioGroup>
          </div>
          <label v-else class="field mt-5 block">
            <span class="label">{{ $t('wizard.folder.name') }}</span>
            <UInput v-model="f.newFolder" class="w-full" :color="folderInvalid ? 'error' : undefined" :placeholder="$t('wizard.folder.namePh')" autocomplete="off" />
            <span v-if="folderInvalid" class="hint text-error" role="alert">{{ $t('wizard.folder.invalidChars') }}</span>
            <span v-else class="hint">{{ $t('wizard.folder.nameHint') }}</span>
          </label>
          <UAlert v-if="restricted" color="warning" icon="i-lucide-lock" class="my-3.5" :description="$t('wizard.folder.restrictedNote')" />
          <div v-if="canNext" class="preview preview-mini accent-scope" :style="accentStyle(f.color)" aria-hidden="true">
            <CourseIcon :course="{ title: f.title || folderName, short: f.short || suggestShortCode(f.title || folderName), icon: f.icon }" :size="32" />
            <div class="min-w-0">
              <p class="pv-title">{{ f.title || folderName }}</p>
              <p class="pv-short m-0">{{ f.short || suggestShortCode(f.title || folderName) || 'NEW' }} · {{ $t(`lang.${f.primary}`) }}</p>
            </div>
          </div>
          <p v-if="canNext" class="small muted quick-hint">
            {{ isNewEmpty ? $t('wizard.quick.hintSources', { title: f.title || folderName }) : $t('wizard.quick.hint') }}
          </p>
        </template>

        <!-- 2. identity -->
        <template v-else-if="step === 1">
          <h2>{{ $t('wizard.identity.title') }}</h2>
          <div class="two-col">
            <label class="field">
              <span class="label">{{ $t('wizard.identity.name') }}</span>
              <UInput v-model="f.title" class="w-full" required :placeholder="$t('wizard.identity.namePh')" />
            </label>
            <label class="field">
              <span class="label">{{ $t('wizard.identity.short') }}</span>
              <UInput v-model="f.short" class="w-full" maxlength="12" :placeholder="shortPlaceholder" />
              <span class="hint">{{ $t('wizard.identity.shortHint') }}</span>
            </label>
          </div>
          <ColorSwatchPicker v-model="f.color" :label="$t('wizard.identity.color')" :custom-label="$t('wizard.identity.custom')" name="new-course-color" />
          <label class="field">
            <span class="label">{{ $t('courseIcon.label') }}</span>
            <USelect
              :model-value="f.icon || AUTO_ICON"
              :items="iconItems"
              class="w-full"
              :aria-label="$t('courseIcon.label')"
              @update:model-value="f.icon = $event === AUTO_ICON ? '' : String($event ?? '')"
            >
              <template #leading>
                <IconGlyph :spec="f.icon || suggestIcon(f.title || folderName, f.short)" class="size-4" />
              </template>
            </USelect>
          </label>
          <div class="preview accent-scope" :style="accentStyle(f.color)" aria-hidden="true">
            <CourseIcon :course="{ title: f.title || folderName, short: f.short, icon: f.icon }" :size="40" />
            <div>
              <p class="pv-title">{{ f.title || $t('wizard.identity.namePh') }}</p>
              <p class="pv-short">{{ f.short || folderName || 'ABC' }}</p>
              <UButton color="primary" size="xs" tabindex="-1">{{ $t('learn.next') }}</UButton>
              <a class="pv-link">{{ $t('wizard.identity.linkSample') }}</a>
            </div>
          </div>
        </template>

        <!-- 3. language -->
        <template v-else-if="step === 2">
          <h2>{{ $t('wizard.language.title') }}</h2>
          <p class="muted">{{ $t('wizard.language.intro') }}</p>
          <URadioGroup v-model="f.langs" variant="card" :items="langItems" class="lang-group" :ui="{ fieldset: 'grid gap-2.5 sm:grid-cols-3' }" />
          <fieldset v-if="f.langs === 'both'" class="field" style="margin-top: 20px">
            <legend class="label">{{ $t('wizard.language.primary') }}</legend>
            <CarrelSegmented
              :model-value="f.primary"
              :items="primaryItems"
              size="xs"
              :aria-label="$t('wizard.language.primary')"
              @update:model-value="f.primary = $event as Lang"
            />
            <span class="hint">{{ $t('wizard.language.primaryHint') }}</span>
          </fieldset>
        </template>

        <!-- 4. sources -->
        <template v-else-if="step === 3">
          <h2>{{ $t('wizard.sources.title') }}</h2>
          <URadioGroup v-model="f.mode" variant="card" :items="modeItems" class="mode-group" :ui="{ fieldset: 'grid gap-2.5 sm:grid-cols-3' }" />
          <UAlert v-if="isNewEmpty && f.mode !== 'sources'" color="warning" icon="i-lucide-triangle-alert" class="my-3.5" :description="$t('wizard.sources.emptyWarn')" />
          <label v-if="f.mode !== 'sources'" class="field" style="margin-top: 20px">
            <span class="label">{{ $t('wizard.sources.globs') }}</span>
            <UTextarea v-model="f.materials" autoresize :rows="3" class="w-full globs" :placeholder="$t('wizard.sources.globsPh')" />
            <span class="hint">{{ $t('wizard.sources.globsHint') }}</span>
          </label>
        </template>

        <!-- 5. mission -->
        <template v-else-if="step === 4">
          <h2>{{ $t('wizard.mission.title') }}</h2>
          <p class="muted">{{ $t('wizard.mission.intro') }} {{ $t('wizard.mission.optional') }}</p>
          <div class="preset-row" role="group" :aria-label="$t('wizard.mission.presetsLabel')">
            <span class="small muted">{{ $t('wizard.mission.presetsLabel') }}</span>
            <UButton
              v-for="pk in MISSION_PRESETS"
              :key="pk"
              type="button"
              size="xs"
              variant="soft"
              color="neutral"
              @click="applyMissionPreset(pk)"
            >
              {{ $t(`wizard.mission.presets.${pk}.label`) }}
            </UButton>
          </div>
          <div class="field">
            <div class="label-row"><label class="label" for="mission-why">{{ $t('wizard.mission.why') }}</label><PolishButton v-model="f.why" kind="mission_why" size="xs" /></div>
            <UTextarea id="mission-why" v-model="f.why" autoresize :rows="3" class="w-full" :placeholder="$t('wizard.mission.whyPh')" />
          </div>
          <div class="field">
            <div class="label-row"><label class="label" for="mission-goal">{{ $t('wizard.mission.goal') }}</label><PolishButton v-model="f.goal" kind="mission_goal" size="xs" /></div>
            <UTextarea id="mission-goal" v-model="f.goal" autoresize :rows="3" class="w-full" :placeholder="$t('wizard.mission.goalPh')" />
          </div>
          <div class="field">
            <div class="label-row"><label class="label" for="mission-constraints">{{ $t('wizard.mission.constraints') }}</label><PolishButton v-model="f.constraints" kind="mission_constraints" size="xs" /></div>
            <UTextarea id="mission-constraints" v-model="f.constraints" autoresize :rows="3" class="w-full" :placeholder="$t('wizard.mission.constraintsPh')" />
          </div>
          <div class="two-col">
            <label class="field">
              <span class="label">{{ $t('wizard.mission.level') }}</span>
              <UInput v-model="f.level" class="w-full" list="levels" :placeholder="$t('wizard.mission.levelPh')" />
              <datalist id="levels"><option v-for="l in LEVELS" :key="l" :value="l" /></datalist>
            </label>
            <label class="field">
              <span class="label">{{ $t('wizard.mission.examDate') }}</span>
              <UInput v-model="f.examDate" type="date" class="w-full" />
              <span class="hint">{{ $t('wizard.mission.examDateHint') }}</span>
            </label>
          </div>
        </template>

        <!-- 6. review -->
        <template v-else>
          <h2>{{ $t('wizard.review.title') }}</h2>
          <dl class="review">
            <dt>{{ $t('wizard.steps.folder') }}</dt>
            <dd class="mono">{{ folderName }} <UBadge v-if="f.folderKind === 'new'" color="neutral">{{ $t('wizard.review.newFolder') }}</UBadge></dd>
            <dt>{{ $t('wizard.identity.name') }}</dt>
            <dd class="accent-scope flex items-center gap-2" :style="accentStyle(f.color)"><CourseIcon :course="{ title: f.title, short: f.short, icon: f.icon }" :size="22" /> {{ f.title }} <span v-if="f.short" class="muted">· {{ f.short }}</span></dd>
            <dt>{{ $t('wizard.steps.language') }}</dt>
            <dd>{{ languages.map((l) => $t(`lang.${l}`)).join(' + ') }}<span v-if="languages.length > 1" class="muted"> · {{ $t('wizard.review.primary', { l: $t(`lang.${f.primary}`) }) }}</span></dd>
            <dt>{{ $t('wizard.steps.sources') }}</dt>
            <dd>{{ $t(`mode.${f.mode}`) }}<span v-if="f.mode !== 'sources'" class="muted mono small"> · {{ parseMaterialGlobs(f.materials).length ? parseMaterialGlobs(f.materials).join(', ') : $t('wizard.review.allFiles') }}</span></dd>
            <dt v-if="f.level">{{ $t('wizard.mission.level') }}</dt>
            <dd v-if="f.level">{{ f.level }}</dd>
            <dt v-if="f.examDate">{{ $t('wizard.mission.examDate') }}</dt>
            <dd v-if="f.examDate">{{ f.examDate }}</dd>
            <dt>{{ $t('wizard.mission.goal') }}</dt>
            <dd v-if="f.goal || f.why" class="serif">{{ f.goal || f.why }}</dd>
            <dd v-else class="muted">{{ $t('wizard.review.goalDrafted') }}</dd>
          </dl>
          <div class="plan">
            <UCheckbox v-model="f.planNow" :label="$t('wizard.review.planNow')" :description="$t('wizard.review.planNowHint')" />
          </div>
        </template>
      </div>
      </Transition>

      <div class="nav">
        <UButton v-if="step > 0" type="button" variant="ghost" icon="i-lucide-arrow-left" @click="go(step - 1)">{{ $t('common.previous') }}</UButton>
        <span class="spacer"></span>
        <!-- First step: create now with defaults, or go through the details. -->
        <template v-if="step === 0">
          <UButton type="button" variant="outline" :disabled="!canNext" trailing-icon="i-lucide-arrow-right" @click="go(1)">
            {{ $t('wizard.quick.customise') }}
          </UButton>
          <UButton type="submit" color="primary" size="md" :loading="busy" :disabled="busy || !canNext">
            {{ $t('wizard.quick.create') }}
          </UButton>
        </template>
        <UButton v-else-if="step < steps.length - 1" type="submit" color="primary" :disabled="!canNext" trailing-icon="i-lucide-arrow-right">
          {{ $t('common.continue') }}
        </UButton>
        <UButton v-else type="submit" color="primary" size="md" :loading="busy" :disabled="busy || !steps.every((s) => s.ok)">
          {{ $t('wizard.review.create') }}
        </UButton>
      </div>
    </form>
  </div>
</template>

<style scoped>
.w-head { margin: 8px 0 22px; }
.w-head-row { display: flex; align-items: baseline; justify-content: space-between; gap: 10px; flex-wrap: wrap; }
.ready-pill { padding: 2px 9px; border-radius: 999px; background: var(--primary-soft); border: 1px solid var(--primary-line); color: var(--primary); font: 600 var(--fs-xs)/1.3 var(--sans); }
.ready-track { height: 4px; border-radius: 999px; background: var(--surface-3); overflow: hidden; margin-top: 10px; }
.ready-fill { display: block; height: 100%; border-radius: 999px; background: var(--primary); transition: width 220ms var(--ease); }
.preview-mini { margin-top: 16px; padding: 12px 14px; align-items: center; }
.quick-hint { margin: 10px 0 0; }
.preset-row { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; margin: 0 0 16px; }
.back { margin-left: -8px; margin-bottom: 10px; }
.stepper { margin: 0 0 18px; }
.panel { padding: 26px clamp(16px, 4vw, 36px) 20px; }
.step h2 { margin-top: 0; }
.two-col { display: grid; gap: 0 18px; grid-template-columns: repeat(auto-fit, minmax(min(100%, 240px), 1fr)); }
.label-row { display: flex; align-items: center; justify-content: space-between; flex-wrap: wrap; gap: 6px 10px; }
.fade-enter-active, .fade-leave-active { transition: opacity 120ms ease; }
.fade-enter-from, .fade-leave-to { opacity: 0; }
.cands { margin: 20px 0 0; }
.cn { flex: 1; font-weight: 500; }
fieldset.field { border: 0; padding: 0; margin: 0 0 18px; }
.preview {
  position: relative;
  overflow: hidden;
  display: flex;
  flex-wrap: wrap;
  gap: 14px;
  margin-top: 8px;
  padding: 16px;
  border: 1px solid var(--rule);
  border-radius: 12px;
  background: var(--surface);
  box-shadow: var(--shadow-xs);
}
.preview > div { min-width: 0; flex: 1 1 180px; }
.preview::before {
  content: "";
  position: absolute;
  inset: 0 0 auto 0;
  height: 2px;
  background: var(--course-deco);
}
.pv-title { margin: 0 0 2px; font: 600 1.125rem/1.28 var(--serif); color: var(--ink); }
.pv-short { margin: 0 0 10px; font: 500 var(--fs-sm)/1.3 var(--sans); color: var(--muted); }
.pv-link { margin-left: 12px; color: var(--primary); text-decoration: underline; font-size: var(--fs-sm); }
.globs :deep(textarea) { font-family: var(--mono); font-size: var(--fs-sm); min-height: 80px; }
.review { display: grid; grid-template-columns: max-content 1fr; gap: 10px 22px; margin: 0 0 24px; }
.review dt { font: 500 var(--fs-sm) var(--sans); color: var(--muted); padding-top: 3px; }
.review dd { margin: 0; overflow-wrap: anywhere; }
@media (max-width: 560px) { .review { grid-template-columns: 1fr; gap: 2px; } .review dd { margin-bottom: 10px; } }
@media (min-width: 640px) {
}
.plan { padding: 14px; border: 1px solid var(--primary-line); background: var(--primary-soft); border-radius: var(--radius); }
.nav { display: flex; flex-wrap: wrap; gap: 10px; align-items: center; border-top: 1px solid var(--rule); margin-top: 20px; padding-top: 16px; }
.quick-hint { margin: 18px 0 0; }
</style>
