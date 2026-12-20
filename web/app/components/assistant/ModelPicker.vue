<script setup lang="ts">
// T3 Code-inspired provider + model aggregator popover for the assistant composer.
// Features instant search, provider filter pills with official logos, pinned favorites,
// recently used models, keyboard navigation, and concentric geometry.
import { computed, nextTick, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import type { ProviderId } from '~/api/types'
import { store } from '~/lib/storage'
import { useAppStore } from '~/stores/app'
import { useUiStore } from '~/stores/ui'
import ProviderIcon from '../ProviderIcon.vue'

const FAV_KEY = 'carrel.model_favorites'
const RECENT_KEY = 'carrel.model_recents'
const MAX_RECENTS = 4

const props = defineProps<{
  provider: ProviderId
  model: string
}>()

const emit = defineEmits<{
  select: [provider: ProviderId, model: string]
}>()

const { t } = useI18n()
const router = useRouter()
const appStore = useAppStore()
const uiStore = useUiStore()

const open = ref(false)
const query = ref('')
const activeProviderFilter = ref<ProviderId | 'all'>('all')
const showUnavailable = ref(false)
const highlightedIndex = ref(0)
const searchEl = ref<HTMLInputElement | null>(null)
const listEl = ref<HTMLDivElement | null>(null)

const favorites = ref<string[]>(store.get<string[]>(FAV_KEY) ?? [])
const recents = ref<string[]>(store.get<string[]>(RECENT_KEY) ?? [])

const entryKey = (provider: ProviderId, model: string) => `${provider}::${model}`

function parseKey(key: string): { provider: ProviderId; model: string } | null {
  const idx = key.indexOf('::')
  if (idx <= 0) return null
  return { provider: key.slice(0, idx) as ProviderId, model: key.slice(idx + 2) }
}

function splitModelName(full: string): { short: string; scope: string } {
  const slash = full.lastIndexOf('/')
  if (slash > 0 && slash < full.length - 1) {
    return { short: full.slice(slash + 1), scope: full.slice(0, slash) }
  }
  return { short: full, scope: '' }
}

const providers = computed(() => appStore.info?.providers ?? [])
const availableProviders = computed(() => providers.value.filter((p) => p.available))
const unavailableProviders = computed(() => providers.value.filter((p) => !p.available))
const activeProviderInfo = computed(() => providers.value.find((p) => p.id === props.provider))

const displayLabel = computed(() => {
  if (props.model) return splitModelName(props.model).short
  return activeProviderInfo.value?.name || props.provider
})

interface PickerRow {
  key: string
  provider: ProviderId
  providerName: string
  model: string
  shortLabel: string
  scopeLabel: string
  isDefault: boolean
  isFree: boolean
  section: 'pinned' | 'recent' | 'provider'
}

interface PickerSection {
  id: string
  label: string
  providerId?: ProviderId
  rows: PickerRow[]
}

function makeRow(
  provider: ProviderId,
  model: string,
  section: PickerRow['section'],
): PickerRow | null {
  const info = providers.value.find((p) => p.id === provider)
  if (!info || !info.available) return null
  const isDefault = !model
  const { short, scope } = isDefault
    ? { short: info.name, scope: t('assistant.modelDefault') }
    : splitModelName(model)
  return {
    key: entryKey(provider, model),
    provider,
    providerName: info.name,
    model,
    shortLabel: short,
    scopeLabel: isDefault ? scope : scope || info.name,
    isDefault,
    isFree: /free/i.test(model) || (provider === 'opencode' && isDefault),
    section,
  }
}

function matchesQuery(row: PickerRow, q: string): boolean {
  if (!q) return true
  return (
    row.shortLabel.toLowerCase().includes(q) ||
    row.model.toLowerCase().includes(q) ||
    row.providerName.toLowerCase().includes(q) ||
    row.provider.toLowerCase().includes(q) ||
    row.scopeLabel.toLowerCase().includes(q)
  )
}

const favSet = computed(() => new Set(favorites.value))

const sections = computed<PickerSection[]>(() => {
  const q = query.value.trim().toLowerCase()
  const filter = activeProviderFilter.value
  const out: PickerSection[] = []

  // Show pinned and recent quick-access sections when browsing all or matching query.
  const pinnedKeys = new Set<string>()
  const pinnedRows: PickerRow[] = []
  for (const k of favorites.value) {
    const parsed = parseKey(k)
    if (!parsed) continue
    if (filter !== 'all' && parsed.provider !== filter) continue
    const row = makeRow(parsed.provider, parsed.model, 'pinned')
    if (row && matchesQuery(row, q)) {
      pinnedRows.push(row)
      pinnedKeys.add(k)
    }
  }
  if (pinnedRows.length) {
    out.push({ id: 'pinned', label: t('assistant.modelPinned'), rows: pinnedRows })
  }

  if (!q && filter === 'all') {
    const recentRows: PickerRow[] = []
    for (const k of recents.value) {
      if (pinnedKeys.has(k)) continue
      const parsed = parseKey(k)
      if (!parsed) continue
      const row = makeRow(parsed.provider, parsed.model, 'recent')
      if (row) recentRows.push(row)
      if (recentRows.length >= MAX_RECENTS) break
    }
    if (recentRows.length) {
      out.push({ id: 'recent', label: t('assistant.modelRecent'), rows: recentRows })
    }
  }

  const targetProviders =
    filter === 'all'
      ? availableProviders.value
      : availableProviders.value.filter((p) => p.id === filter)

  for (const p of targetProviders) {
    const rows: PickerRow[] = []
    const defRow = makeRow(p.id, '', 'provider')
    if (defRow && matchesQuery(defRow, q)) rows.push(defRow)
    for (const m of p.models ?? []) {
      const row = makeRow(p.id, m, 'provider')
      if (row && matchesQuery(row, q)) rows.push(row)
    }
    if (rows.length) {
      out.push({ id: `prov-${p.id}`, label: p.name, providerId: p.id, rows })
    }
  }

  return out
})

const flatRows = computed(() => sections.value.flatMap((s) => s.rows))

const rowIndexByKey = computed(() => {
  const map = new Map<string, number>()
  let idx = 0
  for (const s of sections.value) {
    for (const r of s.rows) {
      map.set(`${s.id}:${r.key}`, idx++)
    }
  }
  return map
})

const filteredUnavailable = computed(() => {
  const q = query.value.trim().toLowerCase()
  return unavailableProviders.value.filter(
    (p) => !q || p.name.toLowerCase().includes(q) || p.id.toLowerCase().includes(q),
  )
})

const activeModelKey = computed(() => entryKey(props.provider, props.model))

watch(open, async (v) => {
  if (v) {
    query.value = ''
    activeProviderFilter.value = 'all'
    showUnavailable.value = false
    highlightedIndex.value = Math.max(
      0,
      flatRows.value.findIndex((r) => r.key === activeModelKey.value),
    )
    await nextTick()
    searchEl.value?.focus()
    scrollHighlightedIntoView()
  }
})

watch([query, activeProviderFilter], () => {
  highlightedIndex.value = 0
})

function scrollHighlightedIntoView() {
  const el = listEl.value?.querySelector(`[data-mp-idx="${highlightedIndex.value}"]`)
  el?.scrollIntoView({ block: 'nearest' })
}

function onSearchKeydown(e: KeyboardEvent) {
  const total = flatRows.value.length
  if (e.key === 'ArrowDown') {
    e.preventDefault()
    if (!total) return
    highlightedIndex.value = (highlightedIndex.value + 1) % total
    void nextTick(scrollHighlightedIntoView)
  } else if (e.key === 'ArrowUp') {
    e.preventDefault()
    if (!total) return
    highlightedIndex.value = (highlightedIndex.value - 1 + total) % total
    void nextTick(scrollHighlightedIntoView)
  } else if (e.key === 'Enter') {
    const row = flatRows.value[highlightedIndex.value]
    if (row) {
      e.preventDefault()
      pick(row.provider, row.model)
    }
  } else if (e.key === 'Escape') {
    e.preventDefault()
    open.value = false
  }
}

function toggleFavorite(provider: ProviderId, model: string, e: Event) {
  e.stopPropagation()
  const key = entryKey(provider, model)
  const next = favSet.value.has(key)
    ? favorites.value.filter((k) => k !== key)
    : [key, ...favorites.value]
  favorites.value = next
  store.set(FAV_KEY, next)
}

function pick(provider: ProviderId, model: string) {
  const key = entryKey(provider, model)
  const nextRecents = [key, ...recents.value.filter((k) => k !== key)].slice(0, 8)
  recents.value = nextRecents
  store.set(RECENT_KEY, nextRecents)
  emit('select', provider, model)
  open.value = false
}

function goSettings() {
  open.value = false
  uiStore.assistantOpen = false
  void router.push({ name: 'settings' })
}

defineExpose({
  openPicker: () => {
    open.value = true
  },
})
</script>

<template>
  <UPopover v-model:open="open" :content="{ side: 'top', align: 'start', sideOffset: 8 }">
    <button
      type="button"
      class="mp-trigger"
      :title="`${activeProviderInfo?.name || provider}${model ? ' · ' + model : ''} — ${t('assistant.modelPicker')}`"
      :aria-label="t('assistant.modelPicker')"
    >
      <ProviderIcon :provider="provider" :size="14" />
      <span class="mp-trigger-label truncate">{{ displayLabel }}</span>
      <UIcon name="i-lucide-chevron-down" class="size-3 shrink-0 text-muted mp-chev" :class="{ 'is-open': open }" aria-hidden="true" />
    </button>

    <template #content>
      <div class="mp-pop">
        <div class="mp-search-wrap">
          <UIcon name="i-lucide-search" class="size-3.5 shrink-0 text-muted" aria-hidden="true" />
          <input
            ref="searchEl"
            v-model="query"
            type="text"
            class="mp-search"
            :placeholder="t('assistant.modelSearch')"
            :aria-label="t('assistant.modelSearch')"
            @keydown="onSearchKeydown"
          />
          <button
            v-if="query"
            type="button"
            class="mp-clear"
            :aria-label="t('ux.clearSearch')"
            @click="query = ''; searchEl?.focus()"
          >
            <UIcon name="i-lucide-x" class="size-3" aria-hidden="true" />
          </button>
          <span v-else class="mp-count num">{{ flatRows.length }}</span>
        </div>

        <div v-if="availableProviders.length > 1" class="mp-pills" role="tablist" :aria-label="t('assistant.modelPicker')">
          <button
            type="button"
            role="tab"
            class="mp-pill"
            :class="{ active: activeProviderFilter === 'all' }"
            :aria-selected="activeProviderFilter === 'all'"
            @click="activeProviderFilter = 'all'"
          >
            {{ t('analytics.all') }}
          </button>
          <button
            v-for="p in availableProviders"
            :key="p.id"
            type="button"
            role="tab"
            class="mp-pill"
            :class="{ active: activeProviderFilter === p.id }"
            :aria-selected="activeProviderFilter === p.id"
            :title="p.name"
            @click="activeProviderFilter = p.id"
          >
            <ProviderIcon :provider="p.id" :size="12" />
            <span class="truncate">{{ p.name }}</span>
          </button>
        </div>

        <div ref="listEl" class="mp-list" role="listbox" :aria-label="t('assistant.modelPicker')">
          <template v-for="sec in sections" :key="sec.id">
            <div class="mp-group-head">
              <ProviderIcon v-if="sec.providerId" :provider="sec.providerId" :size="12" />
              <UIcon v-else-if="sec.id === 'pinned'" name="i-lucide-star" class="size-3 shrink-0" aria-hidden="true" />
              <UIcon v-else-if="sec.id === 'recent'" name="i-lucide-clock" class="size-3 shrink-0" aria-hidden="true" />
              <span class="mp-group-name">{{ sec.label }}</span>
              <span class="mp-group-count num">{{ sec.rows.length }}</span>
            </div>

            <div
              v-for="m in sec.rows"
              :key="`${sec.id}:${m.key}`"
              :data-mp-idx="rowIndexByKey.get(`${sec.id}:${m.key}`)"
              role="option"
              :aria-selected="activeModelKey === m.key"
              class="mp-item"
              :class="{
                'is-active': activeModelKey === m.key,
                'is-highlighted': highlightedIndex === rowIndexByKey.get(`${sec.id}:${m.key}`),
              }"
              :title="m.model ? `${m.providerName} · ${m.model}` : `${m.providerName} (${t('assistant.modelDefault')})`"
              @mouseenter="highlightedIndex = rowIndexByKey.get(`${sec.id}:${m.key}`) ?? 0"
              @click="pick(m.provider, m.model)"
            >
              <button
                type="button"
                class="mp-star"
                :class="{ 'is-pinned': favSet.has(m.key) }"
                :aria-label="favSet.has(m.key) ? t('assistant.modelUnpin') : t('assistant.modelPin')"
                :title="favSet.has(m.key) ? t('assistant.modelUnpin') : t('assistant.modelPin')"
                @click="toggleFavorite(m.provider, m.model, $event)"
              >
                <UIcon name="i-lucide-star" class="size-3" aria-hidden="true" />
              </button>

              <ProviderIcon v-if="!sec.providerId" :provider="m.provider" :size="14" class="shrink-0" />

              <span class="mp-item-main">
                <span class="mp-item-label truncate" :class="{ mono: !m.isDefault }">{{ m.shortLabel }}</span>
                <span v-if="m.scopeLabel" class="mp-item-scope truncate">{{ m.scopeLabel }}</span>
              </span>

              <span v-if="m.isFree" class="mp-badge is-free">{{ t('assistant.modelFree') }}</span>
              <UIcon
                v-if="activeModelKey === m.key"
                name="i-lucide-check"
                class="size-3.5 shrink-0 text-primary"
                aria-hidden="true"
              />
            </div>
          </template>

          <p v-if="!flatRows.length" class="mp-empty">{{ t('assistant.modelNone') }}</p>

          <template v-if="filteredUnavailable.length">
            <button
              type="button"
              class="mp-unavail-toggle"
              @click="showUnavailable = !showUnavailable"
            >
              <UIcon
                :name="showUnavailable ? 'i-lucide-chevron-down' : 'i-lucide-chevron-right'"
                class="size-3 shrink-0"
                aria-hidden="true"
              />
              <span>{{ t('assistant.modelMoreUnavailable', { n: filteredUnavailable.length }, filteredUnavailable.length) }}</span>
            </button>
            <div v-if="showUnavailable" class="mp-unavail-list">
              <div v-for="p in filteredUnavailable" :key="p.id" class="mp-unavail-row">
                <ProviderIcon :provider="p.id" :size="13" />
                <span class="truncate">{{ p.name }}</span>
                <span class="mp-unavail-tag">{{ t('assistant.modelUnavailable') }}</span>
              </div>
            </div>
          </template>
        </div>

        <footer class="mp-foot">
          <span class="mp-hints" aria-hidden="true">
            <kbd>↑↓</kbd>
            <kbd>↵</kbd>
            <kbd>Esc</kbd>
          </span>
          <button type="button" class="mp-settings-btn" @click="goSettings">
            <UIcon name="i-lucide-sliders-horizontal" class="size-3 shrink-0" aria-hidden="true" />
            <span>{{ t('assistant.modelConfigure') }}</span>
          </button>
        </footer>
      </div>
    </template>
  </UPopover>
</template>

<style scoped src="./modelPicker.css"></style>
