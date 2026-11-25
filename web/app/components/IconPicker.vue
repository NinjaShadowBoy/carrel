<script setup lang="ts">
// Choose a course icon from Lucide (2,100+ icons), Simple Icons (3,500+ real
// brand & tech logos), or generate a custom 24x24 SVG with AI.
import { computed, nextTick, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { api } from '../api/client'
import {
  ICON_CHOICES,
  POPULAR_LOGOS,
  isCustomSvgIcon,
  isSimpleLogoIcon,
  logoTitle,
  plainText,
  rankIcons,
  suggestIcon,
} from '../lib/courseIcon'
import {
  ensureLucideAll,
  ensureSimpleIcons,
  lucideAllNames,
  lucideAllReady,
  simpleIconNames,
  simpleIconsReady,
} from '../lib/iconLoader'
import IconGlyph from './IconGlyph.vue'
import CarrelSegmented from './ui/CarrelSegmented.vue'

const props = defineProps<{ modelValue: string; title: string; short?: string; courseId?: string }>()
const emit = defineEmits<{ 'update:modelValue': [v: string] }>()
const { t } = useI18n()

const SUGGESTED = 7
const MAX_RESULTS = 96

const auto = computed(() => suggestIcon(props.title, props.short))
const suggested = computed(() => rankIcons(props.title, props.short, SUGGESTED))

// If the learner picked an icon/logo/generated SVG that isn't in the top
// suggestions, surface it in the main row so the active choice stays visible.
const extraSelected = computed(() => {
  const v = props.modelValue
  if (!v || suggested.value.includes(v)) return ''
  return v
})

const expanded = ref(false)
const tab = ref<'icons' | 'logos'>('icons')
const filter = ref('')
const genOpen = ref(false)
const genPrompt = ref('')
const generating = ref(false)
const genError = ref('')

const group = ref<HTMLElement | null>(null)
const active = ref('auto')

const tabItems = computed(() => [
  { label: t('courseIcon.tabs.icons'), value: 'icons' },
  { label: t('courseIcon.tabs.logos'), value: 'logos' },
])

watch(expanded, (open) => {
  if (!open) return
  if (tab.value === 'logos') void ensureSimpleIcons()
  else void ensureLucideAll()
})

watch(tab, (next) => {
  filter.value = ''
  if (!expanded.value) return
  if (next === 'logos') void ensureSimpleIcons()
  else void ensureLucideAll()
})

/** Human-readable label for any icon spec. */
function label(spec: string): string {
  if (isCustomSvgIcon(spec)) return t('courseIcon.generated')
  if (isSimpleLogoIcon(spec)) return logoTitle(spec.slice(3))
  const key = `courseIcon.subjects.${spec}`
  const l = t(key)
  return l === key ? spec.replace(/-/g, ' ') : l
}

const curatedIconSet = new Set(ICON_CHOICES)
const popularLogoSet = new Set(POPULAR_LOGOS.map((l) => l.slug))

const browsed = computed<{ items: string[]; total: number; loading: boolean }>(() => {
  const q = plainText(filter.value).trim()
  const qCompact = q.replace(/[^a-z0-9+#]+/g, '')

  if (tab.value === 'logos') {
    if (!simpleIconsReady.value) {
      return { items: [], total: 0, loading: true }
    }
    if (!q) {
      const popular = POPULAR_LOGOS.map((l) => `si:${l.slug}`)
      return { items: popular, total: simpleIconNames.value.length, loading: false }
    }
    const exact: string[] = []
    const prefix: string[] = []
    const contains: string[] = []
    const seen = new Set<string>()
    const add = (bucket: string[], slug: string) => {
      if (seen.has(slug)) return
      seen.add(slug)
      bucket.push(`si:${slug}`)
    }
    for (const l of POPULAR_LOGOS) {
      const hay = [plainText(l.title), l.slug, ...l.words]
      if (hay.some((h) => h === q || h === qCompact)) add(exact, l.slug)
      else if (hay.some((h) => h.startsWith(q) || (qCompact && h.startsWith(qCompact)))) add(prefix, l.slug)
      else if (hay.some((h) => h.includes(q) || (qCompact && h.includes(qCompact)))) add(contains, l.slug)
    }
    for (const slug of simpleIconNames.value) {
      if (popularLogoSet.has(slug)) continue
      if (slug === qCompact || slug === q) add(exact, slug)
      else if (qCompact && slug.startsWith(qCompact)) add(prefix, slug)
      else if (qCompact && slug.includes(qCompact)) add(contains, slug)
    }
    const all = [...exact, ...prefix, ...contains]
    return { items: all.slice(0, MAX_RESULTS), total: all.length, loading: false }
  }

  // Lucide icons tab
  if (!q) {
    const total = lucideAllReady.value ? lucideAllNames.value.length : ICON_CHOICES.length
    return { items: ICON_CHOICES, total, loading: false }
  }
  const exact: string[] = []
  const prefix: string[] = []
  const contains: string[] = []
  const seen = new Set<string>()
  const add = (bucket: string[], name: string) => {
    if (seen.has(name)) return
    seen.add(name)
    bucket.push(name)
  }
  const pool = lucideAllReady.value ? [...ICON_CHOICES, ...lucideAllNames.value.filter((n) => !curatedIconSet.has(n))] : ICON_CHOICES
  for (const name of pool) {
    const spaced = name.replace(/-/g, ' ')
    const lbl = plainText(label(name))
    if (name === q || spaced === q || lbl === q) add(exact, name)
    else if (name.startsWith(q) || spaced.startsWith(q) || lbl.startsWith(q)) add(prefix, name)
    else if (name.includes(q) || spaced.includes(q) || lbl.includes(q)) add(contains, name)
  }
  const all = [...exact, ...prefix, ...contains]
  return { items: all.slice(0, MAX_RESULTS), total: all.length, loading: false }
})

/** Top-row radios in reading order. */
const topRow = computed(() => {
  const list = ['auto', ...suggested.value]
  if (extraSelected.value) list.push(extraSelected.value)
  return list
})
const activeIndex = computed(() => Math.max(0, topRow.value.indexOf(active.value)))

watch(topRow, (list) => {
  if (!list.includes(active.value)) active.value = 'auto'
})
watch(
  () => props.modelValue,
  (v) => {
    const id = v || 'auto'
    if (topRow.value.includes(id)) active.value = id
  },
  { immediate: true },
)

function choose(id: string) {
  active.value = id
  emit('update:modelValue', id === 'auto' ? '' : id)
}

async function focusAt(i: number) {
  const list = topRow.value
  const id = list[i]
  if (!id) return
  active.value = id
  await nextTick()
  group.value?.querySelectorAll<HTMLElement>('[role="radio"]')[i]?.focus()
}

async function move(step: number) {
  const list = topRow.value
  const next = (activeIndex.value + step + list.length) % list.length
  await focusAt(next)
}

function onKey(e: KeyboardEvent) {
  if (!(e.target as HTMLElement | null)?.closest('[role="radio"]')) return
  if (e.key === 'ArrowRight' || e.key === 'ArrowDown') {
    e.preventDefault()
    void move(1)
  } else if (e.key === 'ArrowLeft' || e.key === 'ArrowUp') {
    e.preventDefault()
    void move(-1)
  } else if (e.key === 'Home') {
    e.preventDefault()
    void focusAt(0)
  } else if (e.key === 'End') {
    e.preventDefault()
    void focusAt(topRow.value.length - 1)
  } else if (e.key === 'Enter' || e.key === ' ') {
    e.preventDefault()
    choose(topRow.value[activeIndex.value])
  }
}

async function generate() {
  if (generating.value) return
  if (!props.title.trim() && !genPrompt.value.trim()) return
  generating.value = true
  genError.value = ''
  try {
    const res = await api.generateIcon({
      title: props.title.trim(),
      short: props.short?.trim() || undefined,
      prompt: genPrompt.value.trim() || undefined,
      course_id: props.courseId || undefined,
    })
    emit('update:modelValue', res.icon)
  } catch (e) {
    genError.value = e instanceof Error ? e.message : String(e)
  } finally {
    generating.value = false
  }
}

function toggleBrowse() {
  expanded.value = !expanded.value
  if (expanded.value) genOpen.value = false
}

function toggleGenerate() {
  genOpen.value = !genOpen.value
  if (genOpen.value) expanded.value = false
}
</script>

<template>
  <div class="flex flex-col gap-2">
    <!-- Primary row: Automatic + smart suggestions (logos & subject icons) + active custom choice -->
    <div
      ref="group"
      role="radiogroup"
      :aria-label="$t('courseIcon.label')"
      class="flex flex-wrap items-center gap-1.5"
      @keydown="onKey"
    >
      <button
        type="button"
        role="radio"
        :aria-checked="!modelValue"
        :tabindex="activeIndex === 0 ? 0 : -1"
        class="flex h-9 cursor-pointer items-center gap-1.5 rounded-[8px] px-2.5 text-[13px] ring ring-default transition-colors hover:bg-muted"
        :class="!modelValue ? 'bg-muted font-medium text-highlighted ring-(--ui-border-accented)' : 'text-muted'"
        @click="choose('auto')"
      >
        <IconGlyph :spec="auto" class="size-4" />{{ $t('courseIcon.auto') }}
      </button>

      <button
        v-for="i in suggested"
        :key="i"
        type="button"
        role="radio"
        :aria-checked="modelValue === i"
        :aria-label="label(i)"
        :title="label(i)"
        :tabindex="topRow.indexOf(i) === activeIndex ? 0 : -1"
        class="relative grid size-9 cursor-pointer place-items-center rounded-[8px] ring ring-default transition-colors"
        :class="modelValue === i ? 'bg-(--primary) text-(--primary-ink) ring-(--primary)' : 'text-toned hover:bg-muted hover:text-highlighted'"
        @click="choose(i)"
      >
        <IconGlyph :spec="i" class="size-4" />
        <span
          v-if="!modelValue && i === auto"
          class="absolute -top-0.5 -right-0.5 size-1.5 rounded-full bg-(--ui-border-accented)"
        />
      </button>

      <button
        v-if="extraSelected"
        type="button"
        role="radio"
        :aria-checked="true"
        :aria-label="label(extraSelected)"
        :title="label(extraSelected)"
        :tabindex="topRow.indexOf(extraSelected) === activeIndex ? 0 : -1"
        class="relative grid size-9 cursor-pointer place-items-center rounded-[8px] bg-(--primary) text-(--primary-ink) ring ring-(--primary) transition-colors"
        @click="choose(extraSelected)"
      >
        <IconGlyph :spec="extraSelected" class="size-4" />
      </button>
    </div>

    <!-- Action bar: Browse full library (Icons + Logos) | Generate with AI -->
    <div class="flex flex-wrap items-center gap-1.5">
      <button
        type="button"
        :aria-expanded="expanded"
        class="flex h-8 cursor-pointer items-center gap-1.5 rounded-[8px] px-2.5 text-[13px] ring ring-default transition-colors hover:bg-muted hover:text-highlighted"
        :class="expanded ? 'bg-muted font-medium text-highlighted ring-(--ui-border-accented)' : 'text-muted'"
        @click="toggleBrowse"
      >
        <UIcon name="i-lucide-layout-grid" class="size-3.5" />
        {{ $t('courseIcon.browse') }}
        <UIcon :name="expanded ? 'i-lucide-chevron-up' : 'i-lucide-chevron-down'" class="size-3.5" />
      </button>

      <button
        type="button"
        :aria-expanded="genOpen"
        class="flex h-8 cursor-pointer items-center gap-1.5 rounded-[8px] px-2.5 text-[13px] ring ring-default transition-colors hover:bg-muted hover:text-highlighted"
        :class="genOpen ? 'bg-muted font-medium text-highlighted ring-(--ui-border-accented)' : 'text-muted'"
        @click="toggleGenerate"
      >
        <UIcon name="i-lucide-sparkles" class="size-3.5" />
        {{ $t('courseIcon.generateBtn') }}
      </button>
    </div>

    <!-- AI icon generator drawer -->
    <div v-if="genOpen" class="flex flex-col gap-2.5 rounded-[10px] border border-(--ui-border) bg-default p-3">
      <div class="flex flex-wrap items-center gap-2">
        <UInput
          v-model="genPrompt"
          type="text"
          size="sm"
          class="min-w-44 flex-1"
          :disabled="generating"
          :placeholder="$t('courseIcon.generatePromptPh')"
          @keydown.enter.prevent="generate"
        />
        <UButton
          type="button"
          color="primary"
          size="sm"
          icon="i-lucide-sparkles"
          :loading="generating"
          :disabled="generating || (!title.trim() && !genPrompt.trim())"
          @click="generate"
        >
          {{ isCustomSvgIcon(modelValue) ? $t('courseIcon.regenerate') : $t('courseIcon.generateAction') }}
        </UButton>
      </div>
      <p v-if="genError" class="m-0 text-xs text-error">{{ genError }}</p>
      <p v-else class="m-0 text-xs text-muted">{{ $t('courseIcon.generateHint') }}</p>
    </div>

    <!-- Full library browser (Icons + Real Logos) -->
    <div v-if="expanded" class="flex flex-col gap-2.5 rounded-[10px] border border-(--ui-border) bg-default p-3">
      <div class="flex flex-wrap items-center gap-2">
        <CarrelSegmented
          :model-value="tab"
          :items="tabItems"
          size="xs"
          :aria-label="$t('courseIcon.browse')"
          @update:model-value="tab = $event as 'icons' | 'logos'"
        />
        <UInput
          v-model="filter"
          type="text"
          size="sm"
          icon="i-lucide-search"
          class="min-w-44 flex-1"
          :ui="{ base: 'text-[13px]' }"
          :placeholder="tab === 'logos' ? $t('courseIcon.filterLogos') : $t('courseIcon.filter')"
        />
      </div>

      <div v-if="browsed.loading" class="py-6 text-center text-xs text-muted">
        {{ $t('common.loading') }}
      </div>
      <div
        v-else-if="browsed.items.length"
        class="grid max-h-60 grid-cols-[repeat(auto-fill,minmax(36px,1fr))] gap-1.5 overflow-y-auto p-0.5"
      >
        <button
          v-for="item in browsed.items"
          :key="item"
          type="button"
          :aria-pressed="modelValue === item"
          :aria-label="label(item)"
          :title="label(item)"
          class="relative grid size-9 cursor-pointer place-items-center rounded-[8px] ring ring-default transition-colors"
          :class="modelValue === item ? 'bg-(--primary) text-(--primary-ink) ring-(--primary)' : 'text-toned hover:bg-muted hover:text-highlighted'"
          @click="choose(item)"
        >
          <IconGlyph :spec="item" class="size-4" />
        </button>
      </div>
      <p v-else class="m-0 py-4 text-center text-xs text-muted">
        {{ $t('courseIcon.noMatch') }}
      </p>

      <p v-if="!browsed.loading && browsed.total > 0" class="m-0 text-xs text-muted tabular-nums">
        <template v-if="!filter.trim()">
          {{ $t('courseIcon.catalogHint', { shown: browsed.items.length, total: browsed.total }) }}
        </template>
        <template v-else-if="browsed.total > browsed.items.length">
          {{ $t('courseIcon.moreMatches', { shown: browsed.items.length, total: browsed.total }) }}
        </template>
        <template v-else>
          {{ $t('courseIcon.matchCount', { n: browsed.total }) }}
        </template>
      </p>
    </div>
  </div>
</template>
