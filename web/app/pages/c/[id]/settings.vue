<script setup lang="ts">
// #slice packages
import { downloadUrl, exportUrl } from '~/api/client'
// #end packages
// #slice notebook
import { downloadNotebookExport, type NotebookExportFormat } from '~/api/client'
// #end notebook
definePageMeta({ name: 'course-settings', tab: true })
import { computed, onBeforeUnmount, reactive, ref, watch } from 'vue'
import { onBeforeRouteLeave, useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import CarrelSegmented from '~/components/ui/CarrelSegmented.vue'
import { confirmDependents, confirmDialog } from '~/stores/confirm'
import JobButton from '~/components/JobButton.vue'
import MaterialsBrowser from '~/components/MaterialsBrowser.vue'
import { api, ApiError } from '~/api/client'
import type { Course, Lang } from '~/api/types'
import { onDevice } from '~/stores/app'
import { useCourse } from '~/stores/course'
import { findJob, startJob } from '~/stores/jobs'
import { loadCourses, rememberCourse } from '~/stores/library'
import { reportError, toast } from '~/stores/toasts'
import { applyAccent, parseHex } from '~/lib/color'
import ColorSwatchPicker from '~/components/ColorSwatchPicker.vue'
import { buildLangItems, buildModeItems, daysUntilDate, langChoiceFromList, parseMaterialGlobs, resolveLanguages, type LangChoice } from '~/lib/courseForm'
import IconGlyph from '~/components/IconGlyph.vue'
import { ICON_CHOICES, isCustomSvgIcon, suggestIcon } from '~/lib/courseIcon'
import PolishButton from '~/components/ui/PolishButton.vue'

const { t } = useI18n()
const router = useRouter()
const ctx = useCourse()
const id = computed(() => ctx.id.value)

const f = reactive({
  title: '',
  short: '',
  folder: '',
  color: '',
  icon: '',
  langs: 'en' as LangChoice,
  primary: 'en' as Lang,
  mode: 'materials' as Course['mode'],
  materials: '',
  level: '',
  exam_date: '',
  mission: '',
})
const saving = ref(false)
const deleting = ref(false)
// #slice notebook
const exportingNotebook = ref<NotebookExportFormat | null>(null)
// #end notebook
const deleteFolderAlso = ref(false)
const instructions = ref('')
const showBrowser = ref(false)
const planJob = findJob('course.plan', id.value)

function fill() {
  const c = ctx.course.value!
  f.title = c.title
  f.short = c.short
  f.folder = c.id
  f.color = c.color
  f.icon = c.icon ?? ''
  f.langs = langChoiceFromList(c.languages)
  f.primary = c.primary_language
  f.mode = c.mode
  f.materials = c.materials.join('\n')
  f.level = c.level ?? ''
  f.exam_date = c.exam_date ?? ''
  f.mission = c.mission
}
watch(() => ctx.course.value?.id, fill, { immediate: true })
// preview the colour across the course while editing
watch(
  () => f.color,
  (c) => {
    if (parseHex(c)) applyAccent(c)
  },
)
onBeforeUnmount(() => applyAccent(ctx.course.value?.color ?? null))

const languages = computed<Lang[]>(() => resolveLanguages(f.langs, f.primary))
const globs = computed(() => parseMaterialGlobs(f.materials))

const langItems = computed(() => buildLangItems(t).map(({ label, value }) => ({ label, value })))
const primaryItems = computed(() => (['fr', 'en'] as const).map((l) => ({ label: t(`lang.${l}`), value: l })))
const modeItems = computed(() => buildModeItems(t))
const AUTO_ICON = '__carrel_auto__'
const iconItems = computed(() => {
  const auto = suggestIcon(f.title, f.short)
  const items: { label: string; value: string; icon?: string }[] = [
    { label: t('courseIcon.auto'), value: AUTO_ICON, icon: `i-lucide-${auto}` },
    ...ICON_CHOICES.map((name) => ({
      label: t(`courseIcon.subjects.${name}`),
      value: name,
      icon: `i-lucide-${name}`,
    })),
  ]
  if (f.icon && !ICON_CHOICES.includes(f.icon)) {
    items.splice(1, 0, {
      label: isCustomSvgIcon(f.icon) ? t('courseIcon.generated') : f.icon,
      value: f.icon,
    })
  }
  return items
})
function setLangs(l: LangChoice) {
  f.langs = l
  if (l !== 'both') f.primary = l
}

const patch = computed(() => {
  const c = ctx.course.value!
  const p: Partial<Course> & { mission?: string; folder?: string } = {}
  if (f.title.trim() !== c.title) p.title = f.title.trim()
  if (f.short.trim() !== c.short) p.short = f.short.trim()
  if (f.folder.trim() && f.folder.trim() !== c.id) p.folder = f.folder.trim()
  if (f.color !== c.color && parseHex(f.color)) p.color = f.color
  if (f.icon !== (c.icon ?? '')) p.icon = f.icon
  if (languages.value.join() !== c.languages.join()) p.languages = languages.value
  if (f.primary !== c.primary_language) p.primary_language = f.primary
  if (f.mode !== c.mode) p.mode = f.mode
  if (globs.value.join('\n') !== c.materials.join('\n')) p.materials = globs.value
  if (f.level.trim() !== (c.level ?? '')) p.level = f.level.trim()
  if (f.exam_date !== (c.exam_date ?? '')) p.exam_date = f.exam_date
  if (f.mission !== c.mission) p.mission = f.mission
  return p
})
const dirtyCount = computed(() => Object.keys(patch.value).length)
const dirty = computed(() => dirtyCount.value > 0)
const examCountdownText = computed(() => {
  const days = daysUntilDate(f.exam_date)
  if (days === null) return ''
  if (days === 0) return t('courseSettings.examCountdown.today')
  if (days > 0) return t('courseSettings.examCountdown.inDays', days)
  return t('courseSettings.examCountdown.past', Math.abs(days))
})

onBeforeRouteLeave(async () => {
  if (!dirty.value || saving.value || deleting.value) return true
  return confirmDialog({
    title: t('ux.confirmLeaveUnsaved'),
    confirmLabel: t('ux.leaveAnyway'),
    cancelLabel: t('ux.stay'),
  })
})

async function save() {
  saving.value = true
  try {
    const prevId = id.value
    const c = await api.updateCourse(prevId, patch.value)
    ctx.course.value = c
    if (c.id !== prevId) {
      await loadCourses()
      await router.replace({ name: 'course-settings', params: { id: c.id } })
    } else {
      rememberCourse(c)
    }
    fill()
    toast({ kind: 'ok', title: t('courseSettings.saved') })
  } catch (e) {
    reportError(e, t('courseSettings.saveFailed'))
  } finally {
    saving.value = false
  }
}
async function deleteCourse() {
  const c = ctx.course.value
  if (!c) return
  const ok = await confirmDialog({
    title: t('lifecycle.confirmDeleteCourse', { title: c.title }),
    description: t('lifecycle.deleteCourseHint'),
    confirmLabel: t('lifecycle.deleteCourse'),
    danger: true,
  })
  if (!ok) return
  deleting.value = true
  try {
    let res
    try {
      res = await api.deleteCourse(c.id, { force: false, delete_folder: deleteFolderAlso.value })
    } catch (e) {
      if (e instanceof ApiError && e.code === 'HAS_DEPENDENTS' && e.dependents?.length) {
        if (!(await confirmDependents(c.title, e))) {
          deleting.value = false
          return
        }
        res = await api.deleteCourse(c.id, { force: true, delete_folder: deleteFolderAlso.value })
      } else {
        throw e
      }
    }
    await loadCourses()
    await router.replace({ name: 'home' })
    if (!res.already_deleted) toast({ kind: 'ok', title: t('lifecycle.deletedToast', { label: c.title }) })
  } catch (e) {
    deleting.value = false
    reportError(e)
  }
}
function addGlob(path: string) {
  if (!globs.value.includes(path)) f.materials = [...globs.value, path].join('\n')
}
async function replan() {
  const p: Record<string, unknown> = {}
  if (instructions.value.trim()) p.instructions = instructions.value.trim()
  if (await startJob('course.plan', id.value, ctx.withAttach(p))) instructions.value = ''
}
// #slice notebook
async function exportNotebook(format: NotebookExportFormat) {
  if (exportingNotebook.value) return
  exportingNotebook.value = format
  try {
    const file = await downloadNotebookExport(id.value, format)
    toast({ kind: 'ok', title: t('share.notebook.done', { file }) })
  } catch (e) {
    reportError(e, t('share.notebook.failed'))
  } finally {
    exportingNotebook.value = null
  }
}
// #end notebook
</script>

<template>
  <form class="cs" @submit.prevent="save">
    <section class="grp">
      <h2 class="h">{{ $t('courseSettings.identity') }}</h2>
      <div class="two-col">
        <label class="field"><span class="label">{{ $t('wizard.identity.name') }}</span><UInput v-model="f.title" class="w-full" required /></label>
        <label class="field"><span class="label">{{ $t('wizard.identity.short') }}</span><UInput v-model="f.short" class="w-full" maxlength="12" /></label>
      </div>
      <label v-if="!onDevice()" class="field">
        <span class="label">{{ $t('lifecycle.courseFolder') }}</span>
        <UInput v-model="f.folder" class="w-full" />
        <span class="hint">{{ $t('lifecycle.courseFolderHint') }}</span>
      </label>
      <ColorSwatchPicker v-model="f.color" :label="$t('wizard.identity.color')" :custom-label="$t('wizard.identity.custom')" name="course-settings-color" show-value />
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
            <IconGlyph :spec="f.icon || suggestIcon(f.title, f.short)" class="size-4" />
          </template>
        </USelect>
      </label>
      <div class="two-col">
        <label class="field"><span class="label">{{ $t('wizard.mission.level') }}</span><UInput v-model="f.level" class="w-full" /></label>
        <label class="field">
          <span class="label">{{ $t('wizard.mission.examDate') }}</span>
          <UInput v-model="f.exam_date" type="date" class="w-full" />
          <span v-if="examCountdownText" class="hint" :class="(daysUntilDate(f.exam_date) ?? 0) >= 0 ? 'text-primary' : ''">{{ examCountdownText }}</span>
        </label>
      </div>
    </section>

    <section class="grp">
      <h2 class="h">{{ $t('wizard.steps.language') }}</h2>
      <CarrelSegmented
        :model-value="f.langs"
        :items="langItems"
        size="xs"
        :aria-label="$t('wizard.steps.language')"
        @update:model-value="setLangs($event as LangChoice)"
      />
      <fieldset v-if="f.langs === 'both'" class="field" style="margin-top: 14px">
        <legend class="label">{{ $t('wizard.language.primary') }}</legend>
        <CarrelSegmented
          :model-value="f.primary"
          :items="primaryItems"
          size="xs"
          :aria-label="$t('wizard.language.primary')"
          @update:model-value="f.primary = $event as Lang"
        />
      </fieldset>
    </section>

    <section class="grp">
      <h2 class="h">{{ $t('wizard.steps.sources') }}</h2>
      <URadioGroup v-model="f.mode" variant="card" :items="modeItems" class="mode-grid" :ui="{ fieldset: 'grid gap-2.5 sm:grid-cols-3' }" />
      <template v-if="f.mode !== 'sources'">
        <label class="field" style="margin-top: 16px">
          <span class="label">{{ $t('wizard.sources.globs') }}</span>
          <UTextarea v-model="f.materials" autoresize :rows="3" class="w-full globs" :placeholder="$t('wizard.sources.globsPh')" />
          <span class="hint">{{ $t('wizard.sources.globsHint') }}</span>
        </label>
        <UButton type="button" variant="ghost" size="xs" icon="i-lucide-folder" :aria-expanded="showBrowser" @click="showBrowser = !showBrowser">
          {{ $t('courseSettings.browse') }}
        </UButton>
        <div v-if="showBrowser" class="browser">
          <p class="small muted">{{ $t('courseSettings.browseHint') }}</p>
          <MaterialsBrowser :course="id" @pick="(p) => addGlob(p)" />
        </div>
      </template>
      <div class="field ro">
        <span class="label">{{ $t('courseSettings.restricted') }}</span>
        <p class="small">
          <UBadge :color="ctx.course.value!.restricted ? 'warning' : 'neutral'">{{ ctx.course.value!.restricted ? $t('common.yes') : $t('common.no') }}</UBadge>
          <span class="muted"> {{ $t('courseSettings.restrictedHint') }}</span>
        </p>
      </div>
    </section>

    <section class="grp">
      <div class="section-title"><h2 class="h">{{ $t('courseSettings.mission') }}</h2><PolishButton v-model="f.mission" kind="mission" :course-id="id" /></div>
      <p class="small muted">{{ $t('courseSettings.missionHint') }}</p>
      <label class="sr-only" for="mission">{{ $t('courseSettings.mission') }}</label>
      <UTextarea id="mission" v-model="f.mission" :rows="12" class="w-full mono-ish" />
    </section>

    <div class="savebar" :class="{ dirty }">
      <span class="small" :class="dirty ? 'text-ink font-medium' : 'muted'">{{ dirty ? $t('courseSettings.unsavedCount', dirtyCount) : $t('courseSettings.upToDate') }}</span>
      <span class="spacer"></span>
      <UButton type="button" variant="ghost" :disabled="!dirty" @click="fill">{{ $t('common.reset') }}</UButton>
      <UButton type="submit" color="primary" :disabled="!dirty || saving" :loading="saving">{{ $t('common.save') }}</UButton>
    </div>

    <section class="grp">
      <h2 class="h">{{ $t('courseSettings.replan') }}</h2>
      <p class="small muted">{{ $t('courseSettings.replanHint') }}</p>
      <label class="field">
        <span class="label-row"><span class="label">{{ $t('courseSettings.instructions') }}</span><PolishButton v-model="instructions" kind="instructions" :course-id="id" /></span>
        <UTextarea v-model="instructions" :rows="3" class="w-full" :placeholder="$t('courseSettings.instructionsPh')" />
      </label>
      <JobButton :job="planJob" :label="$t('courseSettings.replanBtn')" :running-label="$t('learn.planning')" icon="refresh" @start="replan" />
    </section>

    <!-- #slice notebook -->
    <section v-if="!onDevice()" class="grp">
      <h2 class="h">{{ $t('share.notebook.section') }}</h2>
      <div class="export-card">
        <div class="export-head">
          <img src="/icons/notebooklm.svg" alt="" aria-hidden="true" class="nb-logo" width="18" height="18" />
          <strong>{{ $t('share.notebook.export') }}</strong>
        </div>
        <p class="small muted">{{ $t('share.notebook.sectionHint') }} {{ $t('share.notebook.hint') }}</p>
        <p v-if="ctx.course.value?.restricted" class="small muted">{{ $t('share.notebook.restricted') }}</p>
        <div v-else class="export-actions">
          <UButton type="button" color="primary" variant="soft" size="sm" icon="i-lucide-download" :loading="exportingNotebook === 'txt'" :disabled="!!exportingNotebook" @click="exportNotebook('txt')">{{ $t('share.notebook.btnTxt') }}</UButton>
          <UButton type="button" variant="ghost" size="sm" icon="i-lucide-file-text" :loading="exportingNotebook === 'md'" :disabled="!!exportingNotebook" @click="exportNotebook('md')">{{ $t('share.notebook.btnMd') }}</UButton>
        </div>
      </div>
    </section>
    <!-- #end notebook -->
    <!-- #slice packages -->
    <section v-if="!onDevice()" class="grp">
      <div class="export-card">
        <strong>{{ $t('share.notebook.carrelTitle') }}</strong>
        <p class="small muted">{{ $t('share.hint') }}</p>
        <div class="export-actions">
          <UButton type="button" variant="outline" size="sm" icon="i-lucide-package" @click="downloadUrl(exportUrl(id, 'course'))">{{ $t('share.notebook.carrelCourse') }}</UButton>
          <UButton type="button" variant="ghost" size="sm" icon="i-lucide-graduation-cap" @click="downloadUrl(exportUrl(id, 'exam'))">{{ $t('share.notebook.carrelExam') }}</UButton>
        </div>
      </div>
    </section>
    <!-- #end packages -->

    <section v-if="!onDevice()" class="grp danger-zone">
      <h2 class="h text-error">{{ $t('lifecycle.deleteCourse') }}</h2>
      <p class="small muted">{{ $t('lifecycle.deleteCourseHint') }}</p>
      <div class="my-3">
        <UCheckbox v-model="deleteFolderAlso" :label="$t('lifecycle.deleteFolderAlso')" />
      </div>
      <UButton type="button" color="error" variant="soft" icon="i-lucide-trash-2" :loading="deleting" @click="deleteCourse">
        {{ $t('lifecycle.deleteCourse') }}
      </UButton>
    </section>
  </form>
</template>

<style scoped>
.cs { max-width: 860px; margin-inline: auto; }
.grp { padding: 4px 0 22px; border-bottom: 1px solid var(--rule); margin-bottom: 22px; }
.h { font: 600 1.45rem/1.2 var(--serif); margin: 0 0 14px; }
.section-title { display: flex; align-items: center; justify-content: space-between; flex-wrap: wrap; gap: 8px 12px; }
.section-title .h { margin-bottom: 10px; }
.label-row { display: flex; align-items: center; justify-content: space-between; flex-wrap: wrap; gap: 6px 10px; }
.mode-grid :deep([data-slot="item"]) { min-width: 0; align-items: flex-start; height: 100%; }
.mode-grid :deep([data-slot="description"]) { line-height: 1.4; white-space: normal; }
.two-col { display: grid; gap: 0 18px; grid-template-columns: repeat(auto-fit, minmax(min(100%, 240px), 1fr)); }
fieldset.field { border: 0; padding: 0; }
.globs :deep(textarea) { font-family: var(--mono); font-size: var(--fs-sm); min-height: 80px; }
.browser { margin-top: 10px; }
.ro { margin-top: 18px; }
.ro p { margin: 0; }
.mono-ish :deep(textarea) { font: 400 .95rem/1.55 var(--mono); }
.savebar {
  position: sticky; bottom: 10px; z-index: 5; display: flex; gap: 10px; align-items: center; flex-wrap: wrap;
  padding: 12px 16px max(12px, env(safe-area-inset-bottom)); margin: 0 0 26px;
  background: var(--surface); border: 1px solid var(--rule); border-radius: var(--radius-xl); box-shadow: var(--shadow-s);
}
.savebar.dirty { border-color: var(--primary-line); box-shadow: var(--shadow-m); }
.export-card { display: grid; gap: 8px; padding: 14px 16px; border: 1px solid var(--rule); border-radius: 10px; background: var(--surface); }
.export-card + .export-card { margin-top: 12px; }
.export-card p { margin: 0; line-height: 1.45; }
.export-head { display: flex; align-items: center; gap: 8px; }
.nb-logo { width: 18px; height: 18px; flex: none; display: block; }
.export-actions { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; margin-top: 2px; }
.danger-zone { border-bottom: 0; }
</style>
