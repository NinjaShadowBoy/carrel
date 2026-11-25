<script setup lang="ts">
// Import a shared `.carrel` package: read it, pick where it goes, then report
// what it added. The package holds no progress and no course PDFs.
import { computed, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { api } from '../api/client'
import type { ImportResult, ImportTarget, Inspected, PendingPackage } from '../api/types'
import { library } from '../stores/library'
import { reportError } from '../stores/toasts'
import { fmtDate, fmtNumber } from '../lib/format'

const props = defineProps<{
  /** the dropped or picked file */
  file?: File | null
  /** a package found in the library folder */
  pending?: PendingPackage | null
  /** on a course page: the default target */
  course?: string
}>()
const emit = defineEmits<{ imported: [ImportResult] }>()

const { t } = useI18n()
const open = defineModel<boolean>('open', { default: false })

const step = ref<'loading' | 'pick' | 'done'>('loading')
const inspected = ref<Inspected | null>(null)
const error = ref<string | null>(null)
const target = ref('')
const name = ref('')
const overwrite = ref(false)
const busy = ref(false)
const result = ref<ImportResult | null>(null)

const packageName = computed(() => props.pending?.name ?? props.file?.name ?? '')

/** What the package is: the inspected manifest, or what the library listing says. */
const info = computed(() => {
  const m = inspected.value?.manifest
  if (m) {
    return {
      kind: m.kind,
      title: m.course.title,
      lesson: m.lesson,
      created: m.created,
      files: m.files.length,
      lessons: new Set(
        m.files.map((f) => /^study\/lessons\/([^/]+)\//.exec(f.path)?.[1]).filter((x): x is string => !!x),
      ).size,
    }
  }
  const p = props.pending
  if (!p) return null
  return { kind: p.kind, title: p.title, lesson: p.lesson, created: p.created, files: 0, lessons: 0 }
})

/**
 * The places the package can go. For an upload the server lists them; a
 * pending file is not uploaded, so the library itself tells what exists.
 */
const targets = computed<ImportTarget[]>(() => {
  if (inspected.value) return inspected.value.targets
  const p = props.pending
  if (!p) return []
  if (p.kind === 'course') return [{ target: 'new', name: p.title ?? '', possible: true }]
  // A lesson or an exam goes into an existing course.
  return library.cards.map((c) => ({ target: c.id, possible: true }))
})

const courseTitle = (id: string) => library.cards.find((c) => c.id === id)?.title ?? id

const targetItems = computed(() =>
  targets.value.map((tg) => ({
    value: tg.target,
    label: tg.target === 'new' ? t('pkg.newCourse') : courseTitle(tg.target),
    description:
      tg.target === 'new'
        ? t('pkg.folder', { name: name.value || tg.name || '' })
        : (tg.reason ?? (tg.lesson ? t('pkg.lessonId', { id: tg.lesson }) : undefined)),
    disabled: !tg.possible,
  })),
)

const ready = computed(() => !!target.value && (target.value !== 'new' || !!name.value.trim()) && !busy.value)

async function inspect() {
  step.value = 'loading'
  error.value = null
  result.value = null
  inspected.value = null
  overwrite.value = false
  try {
    if (props.pending) {
      inspected.value = null
    } else if (props.file) {
      inspected.value = await api.inspectPackage(props.file)
    } else {
      throw new Error(t('pkg.noFile'))
    }
    choose()
    step.value = 'pick'
  } catch (e) {
    error.value = e instanceof Error ? e.message : String(e)
  }
}

/** Defaults: the course page you dropped it on, else a new course, else the first place it fits. */
function choose() {
  const list = targets.value
  const here = props.course ? list.find((x) => x.target === props.course && x.possible) : undefined
  const fresh = list.find((x) => x.target === 'new' && x.possible)
  target.value = (here ?? fresh ?? list.find((x) => x.possible))?.target ?? ''
  const tg = list.find((x) => x.target === 'new')
  name.value = (tg?.name || inspected.value?.manifest.course.title || props.pending?.title || '').trim()
}

async function run() {
  busy.value = true
  try {
    const o = { target: target.value, name: name.value.trim() || undefined, overwrite: overwrite.value }
    result.value = props.pending ? await api.importPending({ path: props.pending.path, ...o }) : await api.importPackage(props.file!, o)
    step.value = 'done'
    emit('imported', result.value)
  } catch (e) {
    reportError(e, t('pkg.importFailed'))
  } finally {
    busy.value = false
  }
}

const missing = computed(() => result.value?.missing_pdfs.map((p) => p.path) ?? [])
const found = computed(() => result.value?.found_pdfs.map((p) => p.path) ?? [])

// immediate: a caller can mount this dialog already open. A new file or
// package dropped while it is open is inspected again.
watch(
  [open, () => props.file, () => props.pending],
  ([o]) => {
    if (o) void inspect()
  },
  { immediate: true },
)
</script>

<template>
  <UModal v-model:open="open" :title="$t('pkg.title')" :description="packageName || undefined" :ui="{ content: 'max-w-xl', title: 'pe-8' }">
    <template #body>
      <div class="pkg">
        <template v-if="error">
          <UAlert color="error" icon="i-lucide-circle-alert" class="my-3.5" role="alert" :description="$t('pkg.inspectFailed', { error })" />
          <div class="actions"><UButton variant="ghost" @click="open = false">{{ $t('common.close') }}</UButton></div>
        </template>

        <p v-else-if="step === 'loading'" class="muted small pulse">{{ $t('pkg.loading') }}</p>

        <template v-else-if="step === 'pick'">
          <dl v-if="info" class="info">
            <div><dt>{{ $t('pkg.kindLabel') }}</dt><dd>{{ info.kind ? $t(`pkg.kind.${info.kind}`) : $t('pkg.unknown') }}</dd></div>
            <div v-if="info.title"><dt>{{ $t('pkg.courseLabel') }}</dt><dd>{{ info.title }}</dd></div>
            <div v-if="info.lesson"><dt>{{ $t('pkg.lessonLabel') }}</dt><dd class="mono small">{{ info.lesson }}</dd></div>
            <div v-if="info.created"><dt>{{ $t('pkg.createdLabel') }}</dt><dd>{{ fmtDate(info.created, 'date') }}</dd></div>
            <div v-if="info.lessons"><dt>{{ $t('pkg.lessonsLabel') }}</dt><dd class="num">{{ fmtNumber(info.lessons) }}</dd></div>
            <div v-if="info.files"><dt>{{ $t('pkg.filesLabel') }}</dt><dd class="num">{{ fmtNumber(info.files) }}</dd></div>
          </dl>

          <URadioGroup v-if="targetItems.length" v-model="target" variant="card" :items="targetItems" class="target-group" :ui="{ fieldset: 'grid gap-2.5 sm:grid-cols-2' }" :aria-label="$t('pkg.targetLabel')" />
          <UAlert v-else color="warning" icon="i-lucide-triangle-alert" class="my-3.5" :description="$t('pkg.noTarget')" />

          <label v-if="target === 'new'" class="field">
            <span class="label">{{ $t('pkg.nameLabel') }}</span>
            <UInput v-model="name" class="w-full" autocomplete="off" :placeholder="$t('pkg.namePh')" />
          </label>

          <UCheckbox v-if="target && target !== 'new'" v-model="overwrite" :label="$t('pkg.overwrite')" :description="$t('pkg.overwriteHint')" />

          <p class="small muted">{{ $t('pkg.noProgress') }}</p>

          <div class="actions">
            <UButton color="primary" :loading="busy" :disabled="!ready" @click="run">{{ $t('pkg.action') }}</UButton>
            <UButton variant="ghost" :disabled="busy" @click="open = false">{{ $t('common.cancel') }}</UButton>
          </div>
        </template>

        <template v-else-if="result">
          <UAlert
            color="success"
            icon="i-lucide-circle-check"
            class="my-3.5"
            role="status"
            :description="result.created ? $t('pkg.createdCourse', { course: result.course }) : $t('pkg.addedTo', { course: result.course })"
          />

          <ul v-if="result.added.terms || result.added.concepts || result.added.topics" class="added">
            <li>{{ $t('pkg.added', result.added) }}</li>
            <li v-if="result.module">{{ result.module_added ? $t('pkg.moduleAdded', { module: result.module }) : $t('pkg.module', { module: result.module }) }}</li>
          </ul>
          <p v-if="result.renamed_from" class="small">{{ $t('pkg.renamed', { id: result.lesson, from: result.renamed_from }) }}</p>
          <p v-else-if="result.lesson && result.kind === 'lesson'" class="small">{{ $t('pkg.lessonImported', { id: result.lesson }) }}</p>

          <p v-if="result.marked" class="small muted">{{ $t('pkg.pendingDone', { name: result.marked }) }}</p>

          <div v-if="missing.length" class="todo">
            <p>{{ $t('pkg.missingTitle') }}</p>
            <ul class="paths mono small">
              <li v-for="p in missing" :key="p">{{ p }}</li>
            </ul>
          </div>
          <div v-if="found.length" class="todo">
            <p>{{ $t('pkg.foundTitle') }}</p>
            <ul class="paths mono small">
              <li v-for="p in found" :key="p">{{ p }}</li>
            </ul>
          </div>

          <UAlert v-if="result.validation.errors.length" color="error" icon="i-lucide-circle-alert" class="my-3.5" role="alert" :description="$t('pkg.validationErrors')" />
          <ul v-if="result.validation.errors.length" class="paths mono small">
            <li v-for="e in result.validation.errors" :key="e">{{ e }}</li>
          </ul>
          <div v-if="result.validation.warnings.length" class="todo">
            <p>{{ $t('pkg.validationWarnings') }}</p>
            <ul class="paths mono small">
              <li v-for="w in result.validation.warnings" :key="w">{{ w }}</li>
            </ul>
          </div>

          <div class="actions">
            <UButton color="primary" @click="open = false">{{ $t('common.close') }}</UButton>
          </div>
        </template>
      </div>
    </template>
  </UModal>
</template>

<style scoped>
.pkg { display: grid; gap: 14px; }
.info { display: grid; gap: 4px 16px; grid-template-columns: auto 1fr; margin: 0; font-size: var(--fs-ui); }
.info > div { display: contents; }
.info dt { color: var(--muted); }
.info dd { margin: 0; min-width: 0; overflow-wrap: anywhere; }
.field { margin: 0; }
.actions { display: flex; flex-wrap: wrap; gap: 8px; }
.added { margin: 0; padding-left: 18px; font-size: var(--fs-ui); }
.todo p { margin: 0 0 4px; font-size: var(--fs-ui); }
.paths { margin: 0; padding-left: 18px; overflow-wrap: anywhere; }
</style>
