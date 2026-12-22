<script setup lang="ts">
// Choosing or creating the library, shared by the welcome flow and the
// "Open another library" page. A library is a folder whose subfolders are
// courses; the step says so with a small tree, previews the folder picked,
// and catches the common mistake of picking one course's folder.
import { computed, onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import FolderPicker from './FolderPicker.vue'
import Icon from './Icon.vue'
import { api, ApiError } from '../api/client'
import type { DirListing } from '../api/types'
import { app, setInfo } from '../stores/app'
import { confirmDialog } from '../stores/confirm'
import { loadCourses } from '../stores/library'
import { reportError } from '../stores/toasts'
import { baseName, joinPath } from '../lib/paths'

const emit = defineEmits<{ opened: [] }>()
const { t } = useI18n()

const recent = computed(() => app.info?.recent_libraries ?? [])
const kind = ref<'existing' | 'new'>('existing')
const busy = ref(false)

// existing folder
const picker = ref<InstanceType<typeof FolderPicker> | null>(null)
const listing = ref<DirListing | null>(null)
const here = computed(() => listing.value?.path ?? '')
const allSub = computed(() => (listing.value?.dirs ?? []).map(baseName))
// A "study" subfolder is what Carrel adds to a course: not a course itself.
const subfolders = computed(() => allSub.value.filter((n) => n.toLowerCase() !== 'study'))
// One course's folder, picked by mistake: it has Carrel's study folder, or
// files right in it and few subfolders.
const looksLikeCourse = computed(
  () =>
    !!listing.value &&
    (allSub.value.some((n) => n.toLowerCase() === 'study') || ((listing.value.files ?? 0) > 0 && subfolders.value.length <= 3)),
)

// new library
const home = ref('')
const newName = ref(t('library.defaultName'))
const newParent = ref('')
const changingParent = ref(false)
const newPath = computed(() => (newParent.value && newName.value.trim() ? joinPath(newParent.value, newName.value.trim()) : ''))

onMounted(async () => {
  try {
    home.value = (await api.dirs('')).dirs[0] ?? ''
    newParent.value = home.value
  } catch {
    /* the folder picker shows the error */
  }
})

async function openLib(path: string, create = false, force = false) {
  if (!path) return
  busy.value = true
  try {
    setInfo(await api.openLibrary(path, create, force))
    await loadCourses()
    emit('opened')
  } catch (e) {
    if (!force && e instanceof ApiError && e.code === 'HAS_DEPENDENTS' && e.dependents?.length) {
      const n = e.dependents.length
      const ok = await confirmDialog({
        title: e.message,
        description: e.dependents.map((d) => `• ${d.label}`).join('\n'),
        confirmLabel: t('lifecycle.switchActiveJobs', { n }, n),
        danger: true,
      })
      if (ok) {
        busy.value = false
        return openLib(path, create, true)
      }
      return
    }
    reportError(e, t('picker.openFailed'))
  } finally {
    busy.value = false
  }
}

async function removeRecent(path: string) {
  const prev = app.info?.recent_libraries ? [...app.info.recent_libraries] : []
  if (app.info) {
    app.info.recent_libraries = prev.filter((p) => p !== path)
  }
  try {
    const res = await api.removeRecentLibrary(path)
    if (app.info && res.recent_libraries) {
      app.info.recent_libraries = res.recent_libraries
    }
  } catch (e) {
    if (app.info) app.info.recent_libraries = prev
    reportError(e)
  }
}

const kindItems = computed(() => [
  { value: 'existing', label: t('library.existing'), description: t('library.existingHint') },
  { value: 'new', label: t('library.new'), description: t('library.newHint') },
])
</script>

<template>
  <div class="lib-setup">
    <!-- what a library is, in one picture -->
    <figure class="tree" :class="{ 'tree-with-recent': recent.length }" :aria-label="$t('library.treeCaption')">
      <div class="branch"><Icon name="library" /><b>{{ $t('library.treeLibrary') }}/</b><span>{{ $t('library.treeLibraryNote') }}</span></div>
      <div class="branch course"><Icon name="folder" /><b>{{ $t('library.treeCourse') }}/</b><span>{{ $t('library.treeCourseNote') }}</span></div>
      <div class="branch study"><Icon name="book" /><b>study/</b><span>{{ $t('library.treeStudyNote') }}</span></div>
      <div class="branch course"><Icon name="folder" /><b>{{ $t('library.treeCourse2') }}/</b></div>
    </figure>

    <section v-if="recent.length" aria-labelledby="recent-h">
      <h2 id="recent-h" class="h-small">{{ $t('picker.recent') }}</h2>
      <ul class="recent">
        <li v-for="p in recent" :key="p" class="rec-row">
          <button type="button" class="rec" :disabled="busy" @click="openLib(p)">
            <Icon name="library" />
            <span class="nm">{{ baseName(p) }}</span>
            <span class="pth mono small muted">{{ p }}</span>
            <UBadge v-if="app.info?.library?.path === p" color="primary" class="rec-tag">{{ $t('picker.current') }}</UBadge>
          </button>
          <UButton
            v-if="app.info?.library?.path !== p"
            variant="ghost"
            color="neutral"
            size="xs"
            square
            icon="i-lucide-x"
            :aria-label="$t('lifecycle.removeRecent')"
            :title="$t('lifecycle.removeRecent')"
            @click="removeRecent(p)"
          />
        </li>
      </ul>
    </section>

    <URadioGroup v-model="kind" variant="card" :items="kindItems" class="kinds" :ui="{ fieldset: 'library-kind-grid' }" />

    <!-- an existing folder -->
    <!-- v-show: switching between the two keeps the folder picked -->
    <section v-show="kind === 'existing'" class="pane">
      <FolderPicker ref="picker" :start="app.info?.library?.path" @listing="listing = $event" />
      <div v-if="here" class="preview" role="status">
        <UAlert v-if="looksLikeCourse" color="warning" icon="i-lucide-triangle-alert" orientation="horizontal" class="my-3.5" :description="$t('library.looksLikeCourse', { name: baseName(here) })">
          <template v-if="listing?.parent" #actions>
            <UButton color="neutral" size="sm" @click="picker?.open(listing.parent)">
              {{ $t('library.useParent', { name: baseName(listing.parent) }) }}
            </UButton>
          </template>
        </UAlert>
        <p v-else-if="subfolders.length" class="small">
          {{ $t('library.found', subfolders.length) }}
          <span class="mono">{{ subfolders.slice(0, 6).join(', ') }}<template v-if="subfolders.length > 6">, …</template></span>
        </p>
        <p v-else class="small muted">{{ $t('library.emptyFolder') }}</p>
        <UButton color="primary" :loading="busy" :disabled="busy" @click="openLib(here)">
          {{ $t('library.useThis', { name: baseName(here) || here }) }}
        </UButton>
      </div>
    </section>

    <!-- a new library folder -->
    <form v-show="kind === 'new'" class="pane" @submit.prevent="openLib(newPath, true)">
      <label class="field">
        <span class="label">{{ $t('library.newName') }}</span>
        <UInput v-model="newName" class="w-full" autocomplete="off" />
      </label>
      <div class="field">
        <span class="label">{{ $t('library.newWhere') }}</span>
        <p class="where">
          <span class="mono small">{{ newParent || '…' }}</span>
          <UButton type="button" color="neutral" variant="ghost" size="xs" @click="changingParent = !changingParent">
            {{ changingParent ? $t('library.done') : $t('library.change') }}
          </UButton>
        </p>
        <FolderPicker v-if="changingParent" :start="newParent" @change="newParent = $event" />
      </div>
      <p v-if="newPath" class="small muted">{{ $t('library.willCreate') }} <span class="mono">{{ newPath }}</span></p>
      <UButton type="submit" color="primary" :loading="busy" :disabled="busy || !newPath">{{ $t('library.create') }}</UButton>
    </form>
  </div>
</template>

<style scoped>
.lib-setup { display: grid; grid-template-columns: minmax(0, 1fr); overflow-wrap: anywhere; gap: 18px; }
.tree { margin: 0; padding: 14px 16px; border: 1px solid var(--rule); border-radius: var(--radius-l); background: var(--surface); box-shadow: var(--shadow-xs); }
.branch {
  position: relative; display: flex; flex-wrap: wrap; align-items: center; gap: 2px 8px;
  padding: 5px 0 5px 24px; font-size: var(--fs-sm); color: var(--muted);
}
.branch .ico { position: absolute; left: 0; top: 7px; width: 16px; height: 16px; }
.branch b { font: 500 var(--fs-sm)/1.5 var(--mono); color: var(--ink); }
.course { margin-left: 20px; }
.study { margin-left: 40px; }
.study b, .study .ico { color: var(--primary); }
.branch:not(:first-child)::before {
  content: ''; position: absolute; left: -13px; top: 0; height: 15px; width: 10px;
  border: solid var(--rule-strong); border-width: 0 0 1px 1px; border-bottom-left-radius: 4px;
}
.h-small { font: 500 var(--fs-sm) var(--sans); color: var(--muted); margin: 0 0 10px; }
.recent { list-style: none; margin: 0; padding: 0; border-top: 1px solid var(--rule); }
.rec-row { display: flex; align-items: center; gap: 4px; border-bottom: 1px solid var(--rule); }
.rec {
  flex: 1; min-width: 0;
  display: grid; grid-template-columns: 22px minmax(0, 1fr) auto; align-items: center; gap: 4px 12px;
  padding: 12px 10px; border: 0; border-radius: 8px;
  background: none; text-align: left; cursor: pointer;
  transition: background-color var(--t-fast) var(--ease);
}
.rec:hover { background: var(--primary-soft); }
.rec .ico { width: 20px; height: 20px; color: var(--muted); }
.nm { font: 500 1.1rem var(--serif); }
.pth { grid-column: 2 / -1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.rec-tag { grid-column: 3; grid-row: 1; }
.pane { display: grid; gap: 14px; }
.pane .field { margin: 0; }
.preview { display: grid; gap: 10px; justify-items: start; }
.preview p { margin: 0; }
.where { display: flex; flex-wrap: wrap; align-items: center; gap: 6px 8px; margin: 0 0 8px; overflow-wrap: anywhere; }
.kinds :deep(.library-kind-grid) { display: grid; grid-template-columns: 1fr; gap: 10px; }
@media (min-width: 640px) {
  .kinds :deep(.library-kind-grid) { grid-template-columns: repeat(2, minmax(0, 1fr)); }
  .lib-setup:has(.tree-with-recent) { grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); }
  .tree-with-recent { grid-column: 2; grid-row: 1; align-self: start; }
  .lib-setup > section[aria-labelledby="recent-h"] { grid-column: 1; grid-row: 1; }
  .kinds, .pane { grid-column: 1 / -1; }
}
@media (max-width: 560px) {
  .rec { grid-template-columns: 22px 1fr; }
  .pth { grid-column: 2; }
  .rec-tag { grid-column: 2; grid-row: auto; justify-self: start; }
}
@media (pointer: coarse) {
  .rec-row :deep(button) { min-width: 44px; min-height: 44px; }
}
</style>
