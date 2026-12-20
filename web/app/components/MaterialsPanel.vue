<script setup lang="ts">
// Course files by role (course, exercise, notes, work, ignore), with what
// is new since the last plan and the state of each PDF's one-time digest.
// Changing a role writes a learner rule (file or folder) that beats the
// sorting pass and the guesses.
import { computed, onMounted, reactive, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import {
  Accordion,
  AccordionHeader,
  AccordionItem,
  AccordionPanel,
  AccordionTrigger,
} from '@ui-sdk/vue/accordion'
import { Collapsible, CollapsiblePanel } from '@ui-sdk/vue/collapsible'
import Icon from './Icon.vue'
import JobButton from './JobButton.vue'
import LoadingState from './ui/LoadingState.vue'
import { api } from '../api/client'
import type { MaterialFile, MaterialRole, MaterialsOverview } from '../api/types'
import { onDevice } from '../stores/app'
import { useDataCacheStore } from '../stores/cache'
import { findJob, isActive, jobList, onChanged, onJob, startJob, trackJob } from '../stores/jobs'
import { reportError, toast } from '../stores/toasts'
import { confirmDialog } from '../stores/confirm'

const props = defineProps<{ course: string }>()
const { t } = useI18n()
const ROLES: MaterialRole[] = ['course', 'exercise', 'notes', 'work', 'ignore']
const FOLD = 6

const cache = useDataCacheStore()
const ov = ref<MaterialsOverview | null>(cache.peek<MaterialsOverview>(`course:${props.course}:files`))
async function load(force = false) {
  const key = `course:${props.course}:files`
  try {
    ov.value = await cache.swr(key, () => api.files(props.course), { force }, (next) => {
      ov.value = next
    })
  } catch (e) {
    if (!ov.value) reportError(e)
  }
}
onMounted(() => void load(false))
onChanged((e) => {
  if (e.course === props.course && (e.what === 'materials' || e.what === 'syllabus')) void load(true)
})
onJob((j, prev) => {
  if (j.course === props.course && j.type.startsWith('materials.') && prev && isActive(prev) && !isActive(j)) void load(true)
})

const active = (type: string) => jobList.value.filter((j) => j.course === props.course && j.type === type && isActive(j))
const digesting = computed(() => active('materials.digest'))
const sorting = computed(() => active('materials.classify')[0])
const planJob = findJob('course.plan', props.course)
const busy = (f: MaterialFile) => digesting.value.some((j) => j.params?.file === f.path)

interface Folder {
  dir: string
  files: MaterialFile[]
}
const groups = computed(() =>
  ROLES.map((role) => {
    const files = (ov.value?.files ?? []).filter((f) => f.role === role)
    const byDir = new Map<string, MaterialFile[]>()
    for (const f of files) {
      const i = f.path.lastIndexOf('/')
      const d = i < 0 ? '' : f.path.slice(0, i + 1)
      byDir.set(d, [...(byDir.get(d) ?? []), f])
    }
    const singles: MaterialFile[] = []
    const folders: Folder[] = []
    for (const [dir, fs] of [...byDir.entries()].sort(([a], [b]) => a.localeCompare(b))) {
      if (dir && fs.length > FOLD) folders.push({ dir, files: fs })
      else singles.push(...fs)
    }
    return { role, count: files.length, singles, folders }
  }).filter((g) => g.count > 0),
)

const truthPdfs = computed(() => (ov.value?.files ?? []).filter((f) => f.digest))
const readyPdfs = computed(() => truthPdfs.value.filter((f) => f.digest === 'ready').length)
const unplanned = computed(() => new Set(ov.value?.unplanned ?? []))

const saving = ref('')
// folders shown open in the file tree
const openDirs = reactive<Record<string, boolean>>({})
async function setRole(path: string, role: MaterialRole | '') {
  saving.value = path
  try {
    ov.value = await api.setFileRole(props.course, path, role)
  } catch (e) {
    reportError(e)
  } finally {
    saving.value = ''
  }
}
async function prepare() {
  try {
    await api.prepareDigests(props.course)
    for (const j of await api.jobs(props.course)) trackJob(j)
  } catch (e) {
    reportError(e)
  }
}
const repairing = ref(false)
async function repairMissing() {
  repairing.value = true
  try {
    await api.repairCourse(props.course)
    toast({ kind: 'ok', title: t('lifecycle.repairedToast') })
    await load()
  } catch (e) {
    reportError(e)
  } finally {
    repairing.value = false
  }
}
async function removeDigest(f: MaterialFile) {
  const ok = await confirmDialog({ title: t('lifecycle.delete'), description: f.path, confirmLabel: t('lifecycle.delete'), danger: true })
  if (!ok) return
  const prevState = f.digest
  f.digest = 'missing'
  try {
    const res = await api.deleteDigest(props.course, f.path)
    await load()
    if (!res.already_deleted) toast({ kind: 'ok', title: t('lifecycle.deletedToast', { label: f.path }) })
  } catch (e) {
    f.digest = prevState
    reportError(e)
  }
}
const byLabel = (f: MaterialFile) => t(`files.by.${f.by}`)
const roleItems = computed(() => ROLES.map((r) => ({ label: t(`files.role.${r}`), value: r })))
const defaultOpenRoles = ROLES.filter((r) => r !== 'ignore')
</script>

<template>
  <section v-if="ov" class="files">
    <header class="f-head">
      <div class="f-title">
        <h2>{{ t('files.title') }}</h2>
        <p class="small muted">{{ ov.restricted ? t('files.restrictedHint') : t('files.hint') }}</p>
      </div>
      <div class="f-actions">
        <LoadingState v-if="sorting" :label="t('files.sorting')" :since="sorting.started ?? sorting.created" />
        <JobButton
          v-else-if="ov.pending && !ov.restricted"
          :job="undefined"
          :label="t('files.sort', ov.pending)"
          running-label=""
          icon="sparkle"
          variant="small"
          @start="startJob('materials.classify', course, {})"
        />
        <LoadingState v-if="digesting.length" :label="t('files.digesting', { n: digesting.length })" :since="digesting[0].started ?? digesting[0].created" />
        <UButton v-else-if="readyPdfs < truthPdfs.length && !ov.restricted" size="xs" icon="i-lucide-book-check" @click="prepare">
          {{ t('files.prepare', { n: truthPdfs.length - readyPdfs }) }}
        </UButton>
      </div>
    </header>

    <UAlert
      v-if="ov.missing_files?.length"
      color="warning"
      icon="i-lucide-triangle-alert"
      orientation="horizontal"
      class="new-banner"
      :title="t('lifecycle.missingFilesTitle', ov.missing_files.length)"
      :ui="{ description: 'font-mono text-xs truncate' }"
      :description="ov.missing_files.slice(0, 4).join(', ') + (ov.missing_files.length > 4 ? ' …' : '')"
    >
      <template v-if="!onDevice()" #actions>
        <UButton size="xs" color="warning" variant="soft" :loading="repairing" @click="repairMissing">
          {{ t('lifecycle.repairCourse') }}
        </UButton>
      </template>
    </UAlert>

    <UAlert
      v-if="ov.unplanned.length"
      color="primary"
      icon="i-lucide-sparkles"
      orientation="horizontal"
      class="new-banner"
      :title="t('files.newTitle', ov.unplanned.length)"
      :ui="{ description: 'font-mono text-xs truncate' }"
      :description="ov.unplanned.slice(0, 4).join(', ') + (ov.unplanned.length > 4 ? ' …' : '')"
    >
      <template #actions>
        <JobButton :job="planJob" :label="t('files.updatePlan')" :running-label="t('files.updating')" icon="refresh" variant="primary small" @start="startJob('course.plan', course, { update: true })" />
      </template>
    </UAlert>

    <!-- @ui-sdk/vue Accordion: one expandable group per role, with hidden="until-found" -->
    <Accordion v-if="groups.length" multiple hidden-until-found :default-value="defaultOpenRoles">
      <AccordionItem v-for="g in groups" :key="g.role" :value="g.role" class="role">
        <AccordionHeader class="role-hdr">
          <AccordionTrigger class="role-head">
            <UIcon name="i-lucide-chevron-right" class="chev" aria-hidden="true" />
            <span class="role-name">{{ t(`files.role.${g.role}`) }}</span>
            <span class="small muted num">{{ g.count }}</span>
            <span class="small muted role-desc">{{ t(`files.roleHint.${g.role}`) }}</span>
          </AccordionTrigger>
        </AccordionHeader>
        <AccordionPanel class="role-panel">
          <ul class="rows">
            <li v-for="fd in g.folders" :key="fd.dir" class="folder">
              <!-- the role select sits beside the toggle, not inside it -->
              <div class="row">
                <button type="button" class="folder-toggle" :aria-expanded="!!openDirs[fd.dir]" @click="openDirs[fd.dir] = !openDirs[fd.dir]">
                  <span class="st"><Icon name="folder" /></span>
                  <span class="name mono">{{ fd.dir }}</span>
                  <span class="small muted num">{{ t('files.nFiles', fd.files.length) }}</span>
                </button>
                <USelect :model-value="g.role" :items="roleItems" size="sm" class="min-w-40 w-auto shrink-0" :disabled="saving === fd.dir" :aria-label="t('files.roleOf', { path: fd.dir })" @update:model-value="(v: unknown) => setRole(fd.dir, v as MaterialRole)" />
              </div>
              <Collapsible :open="!!openDirs[fd.dir]" @open-change="(v) => (openDirs[fd.dir] = v)">
                <CollapsiblePanel hidden-until-found>
                  <ul class="rows inner">
                    <li v-for="f in fd.files" :key="f.path" class="row">
                      <span class="st"></span>
                      <span class="name mono" :title="f.path">{{ f.path.slice(fd.dir.length) }}</span>
                      <span class="small muted by" :title="f.why">{{ byLabel(f) }}</span>
                      <USelect :model-value="f.role" :items="roleItems" size="sm" class="min-w-40 w-auto shrink-0" :disabled="saving === f.path" :aria-label="t('files.roleOf', { path: f.path })" @update:model-value="(v: unknown) => setRole(f.path, v as MaterialRole)" />
                    </li>
                  </ul>
                </CollapsiblePanel>
              </Collapsible>
            </li>
            <li v-for="f in g.singles" :key="f.path" class="row">
              <span class="st" :class="busy(f) ? 'busy' : f.digest" :title="f.digest ? t(`sources.state.${busy(f) ? 'busy' : f.digest}`) : undefined">
                <span v-if="busy(f)" class="spin"></span>
                <Icon v-else-if="f.digest" :name="f.digest === 'ready' ? 'done' : f.digest === 'stale' ? 'refresh' : 'planned'" />
                <Icon v-else name="lesson" />
              </span>
              <span class="name mono" :title="f.path">
                {{ f.path }}
                <UBadge v-if="unplanned.has(f.path)" color="primary" class="flex-none">{{ t('files.new') }}</UBadge>
              </span>
              <span class="small muted by" :title="f.why">{{ f.pages ? t('sources.pages', f.pages) + ' · ' : '' }}{{ byLabel(f) }}</span>
              <div class="flex items-center gap-1">
                <UButton
                  v-if="!onDevice() && (f.digest === 'ready' || f.digest === 'stale')"
                  variant="ghost"
                  color="neutral"
                  size="xs"
                  square
                  icon="i-lucide-trash-2"
                  :aria-label="t('lifecycle.deleteDigest')"
                  :title="t('lifecycle.deleteDigest')"
                  @click="removeDigest(f)"
                />
                <USelect :model-value="f.role" :items="roleItems" size="sm" class="min-w-40 w-auto shrink-0" :disabled="saving === f.path" :aria-label="t('files.roleOf', { path: f.path })" @update:model-value="(v: unknown) => setRole(f.path, v as MaterialRole)" />
              </div>
            </li>
          </ul>
        </AccordionPanel>
      </AccordionItem>
    </Accordion>
    <p v-else class="small muted empty-files">{{ t('files.none') }}</p>
  </section>
</template>

<style scoped>
.files { margin: 0 0 24px; border: 1px solid var(--rule); border-radius: var(--radius-l); background: var(--surface); }
.f-head { display: flex; gap: 8px 16px; align-items: center; flex-wrap: wrap; padding: 14px 16px; }
.f-title { flex: 1 1 220px; min-width: 0; }
.f-title h2 { font-size: .975rem; margin: 0 0 2px; }
.f-title p { margin: 0; max-width: 62ch; }
.f-actions { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; }
.new-banner { margin: 0 16px 12px; width: auto; }
.role { border-top: 1px solid var(--rule); }
.role-hdr { margin: 0; font: inherit; }
.role-head { display: flex; gap: 10px; align-items: baseline; width: 100%; padding: 10px 16px; cursor: pointer; flex-wrap: wrap; text-align: left; background: none; border: 0; color: inherit; }
.role-head:hover { background: var(--surface-2); }
.role-head:focus-visible { outline-offset: -2px; }
.chev { width: 14px; height: 14px; flex: none; align-self: center; color: var(--faint); transition: transform var(--t-fast); }
.role-head[data-open] .chev { transform: rotate(90deg); }
.role-panel { height: var(--accordion-panel-height); overflow: hidden; transition: height 180ms var(--ease); }
.role-panel[data-starting-style], .role-panel[data-ending-style] { height: 0; }
.role-name { font-weight: 600; font-size: var(--fs-ui); }
.role-desc { flex: 1 1 180px; min-width: 0; }
.rows { list-style: none; margin: 0; padding: 0 16px 8px 34px; }
.rows.inner { padding: 0 0 4px 20px; }
.row { display: grid; grid-template-columns: 18px minmax(0, 1fr) auto auto; gap: 10px; align-items: center; padding: 5px 0; }
.folder-toggle { grid-column: 1 / 4; display: grid; grid-template-columns: subgrid; gap: 10px; align-items: center; padding: 0; text-align: left; background: none; border: 0; cursor: pointer; border-radius: 4px; }
.folder-toggle:hover .name { color: var(--ink); text-decoration: underline; }
.st { display: grid; place-items: center; color: var(--faint); }
.st .ico { width: 15px; height: 15px; }
.st.ready { color: var(--ok); }
.st.stale { color: var(--warn); }
.st.busy { color: var(--primary); }
.name { font-size: var(--fs-sm); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; display: flex; gap: 6px; align-items: center; min-width: 0; }
.by { white-space: nowrap; }
.empty-files { padding: 0 16px 14px; margin: 0; }
@media (max-width: 560px) {
  .rows { padding: 0 12px 8px 14px; }
  .rows.inner { padding: 0 0 4px 12px; }
  .row { grid-template-columns: 18px minmax(0, 1fr) auto; gap: 8px; }
  .row :deep(button[role="combobox"]) { max-width: 7.75rem; }
  .folder-toggle { grid-column: 1 / 3; }
  .folder-toggle .num { display: none; }
  .by { display: none; }
}
@media (pointer: coarse) {
  .row :deep(button[aria-label]) { min-width: 44px; min-height: 44px; }
}
</style>
