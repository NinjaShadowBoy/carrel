<script setup lang="ts">
// The ordered list of AIs a job moves through when one runs out of usage
// (or is signed out), one list per size (fast, balanced, deep). The job's
// own provider always runs first; the list says what comes next. Until the
// learner edits a list it is the automatic one from the back end
// (routing.default_fallbacks, strongest first, free pools last).
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import type { FallbackStep, ProviderId, Settings, Tier } from '../api/types'
import { app, saveSettings } from '../stores/app'
import { tests } from '../stores/aiSetup'
import ProviderIcon from './ProviderIcon.vue'
import CarrelSegmented from './ui/CarrelSegmented.vue'
import { reportError } from '../stores/toasts'
import { arrayMove, usePointerSort } from '../composables/usePointerSort'

const { t } = useI18n()
const s = computed(() => app.info?.settings)
const routing = computed(() => app.info?.routing)
const providers = computed(() => app.info?.providers ?? [])
const tier = ref<Tier>('balanced')
const tierItems = computed(() => (routing.value?.tiers ?? []).map((tr) => ({ label: t(`settings.tier.${tr}`), value: tr })))

const isReady = (id: ProviderId) => Boolean(info(id)?.available) && tests[id]?.ok !== false
const readyProviders = computed(() => providers.value.filter((p) => p.available && tests[p.id]?.ok !== false))
const custom = computed(() => (s.value?.fallbacks?.[tier.value]?.length ?? 0) > 0)
// Only show installed/configured providers in the backup ordering list;
// automatic steps follow the model of each provider and size (model "").
const steps = computed<FallbackStep[]>(() => {
  const raw = custom.value
    ? s.value!.fallbacks![tier.value]!
    : (routing.value?.default_fallbacks[tier.value] ?? []).map((st) => ({ provider: st.provider, model: '' }))
  return raw.filter((st) => isReady(st.provider))
})

const info = (id: ProviderId) => providers.value.find((p) => p.id === id)
const nameOf = (id: ProviderId) => info(id)?.name ?? (id === 'http' ? t('aiSetup.httpName') : id)
/** The model a step runs: its own, else the provider's model for the size. */
function modelOf(st: FallbackStep) {
  if (st.model) return st.model
  if (st.provider === 'http' && s.value?.http_model) return s.value.http_model
  const m = s.value?.tier_models?.[st.provider]?.[tier.value] || routing.value?.tier_models?.[st.provider]?.[tier.value]
  if (m) return m
  if (st.provider === 'codex') return t('settings.codexTier', { effort: routing.value?.codex_effort[tier.value] ?? '' })
  return t('settings.fallback.cliDefault')
}

async function save(list: FallbackStep[]) {
  try {
    await saveSettings({ fallbacks: { [tier.value]: list } } as Partial<Settings>)
  } catch (e) {
    reportError(e, t('settings.saveFailed'))
  }
}
function move(i: number, d: -1 | 1) {
  const j = i + d
  if (j < 0 || j >= steps.value.length) return
  void save(arrayMove(steps.value, i, j))
}
const sortListEl = ref<HTMLElement | null>(null)
const { startDrag } = usePointerSort({
  getContainer: () => sortListEl.value,
  disabled: () => steps.value.length <= 1,
  onDrop: ({ from, to }) => {
    void save(arrayMove(steps.value, from, to))
  },
})
function onRowKeydown(ev: KeyboardEvent, i: number) {
  if (!ev.altKey) return
  if (ev.key === 'ArrowUp') {
    ev.preventDefault()
    move(i, -1)
  } else if (ev.key === 'ArrowDown') {
    ev.preventDefault()
    move(i, 1)
  }
}
function remove(i: number) {
  const list = steps.value.filter((_, k) => k !== i)
  // An empty list would mean "automatic" again; keep at least one step.
  if (list.length) void save(list)
}
const reset = () => save([])

// ------------------------------------------------ adding a step
const addProvider = ref<ProviderId | undefined>()
const addModel = ref('')
const providerItems = computed(() => readyProviders.value.map((p) => ({ label: p.name, value: p.id as ProviderId })))
const modelItems = computed(() => (addProvider.value ? info(addProvider.value)?.models ?? [] : []))
function add() {
  if (!addProvider.value) return
  const st = { provider: addProvider.value, model: addModel.value.trim() }
  if (steps.value.some((x) => x.provider === st.provider && x.model === st.model)) return
  void save([...steps.value, st])
  addProvider.value = undefined
  addModel.value = ''
}
</script>

<template>
  <div class="fb">
    <div class="fb-head">
      <CarrelSegmented
        :model-value="tier"
        :items="tierItems"
        size="xs"
        :aria-label="$t('settings.fallback.size')"
        @update:model-value="tier = $event as Tier"
      />
      <UBadge v-if="!custom" color="neutral" variant="soft" size="sm">{{ $t('settings.fallback.automatic') }}</UBadge>
      <UButton v-else size="xs" variant="ghost" icon="i-lucide-rotate-ccw" @click="reset">{{ $t('settings.fallback.reset') }}</UButton>
    </div>
    <div class="fb-list">
      <div class="fb-row first">
        <span class="fb-grip-spacer" aria-hidden="true" />
        <span class="fb-n num">1</span>
        <span class="fb-main">
          <ProviderIcon :provider="s!.provider" class="fb-ico" />
          <b>{{ $t('settings.fallback.chosen', { name: nameOf(s!.provider) }) }}</b>
        </span>
      </div>
      <ol v-if="steps.length" ref="sortListEl" class="fb-sort-list">
        <li
          v-for="(st, i) in steps"
          :key="st.provider + '|' + st.model"
          data-sort-item
          class="fb-row is-sortable"
          tabindex="0"
          @pointerdown="startDrag($event, i, false)"
          @keydown="onRowKeydown($event, i)"
        >
          <span
            class="fb-grip"
            :aria-label="$t('exam.dragHint')"
            @pointerdown.stop="startDrag($event, i, true)"
          >
            <UIcon name="i-lucide-grip-vertical" class="size-3.5" aria-hidden="true" />
          </span>
          <span class="fb-n num">{{ i + 2 }}</span>
          <span class="fb-main">
            <ProviderIcon :provider="st.provider" class="fb-ico" />
            <b>{{ nameOf(st.provider) }}</b>
            <span class="mono small muted">{{ modelOf(st) }}</span>
            <span v-if="st.provider === s!.provider" class="small muted">· {{ $t('settings.fallback.same') }}</span>
          </span>
          <span class="fb-act" data-no-drag>
            <UButton size="xs" variant="ghost" icon="i-lucide-arrow-up" :disabled="i === 0" :aria-label="$t('settings.fallback.up')" @click="move(i, -1)" />
            <UButton size="xs" variant="ghost" icon="i-lucide-arrow-down" :disabled="i === steps.length - 1" :aria-label="$t('settings.fallback.down')" @click="move(i, 1)" />
            <UButton size="xs" variant="ghost" icon="i-lucide-x" :disabled="steps.length === 1" :aria-label="$t('settings.fallback.remove')" @click="remove(i)" />
          </span>
        </li>
      </ol>
      <p v-else class="small muted fb-empty">{{ $t('settings.fallback.noneReady') }}</p>
    </div>
    <div class="fb-add">
      <USelect
        v-model="addProvider"
        :items="providerItems"
        class="fb-prov"
        :placeholder="$t('settings.fallback.addProvider')"
        :aria-label="$t('settings.fallback.addProvider')"
      >
        <template v-if="addProvider" #leading><ProviderIcon :provider="addProvider" /></template>
        <template #item-leading="{ item }"><ProviderIcon :provider="item.value" /></template>
      </USelect>
      <USelectMenu
        v-model="addModel"
        :items="modelItems"
        create-item
        class="fb-model"
        :disabled="!addProvider"
        :placeholder="$t('settings.fallback.addModel')"
        @create="addModel = $event"
      >
        <template v-if="addProvider" #leading><ProviderIcon :provider="addProvider" :size="15" /></template>
        <template v-if="addProvider" #item-leading><ProviderIcon :provider="addProvider" :size="14" /></template>
      </USelectMenu>
      <UButton size="sm" icon="i-lucide-plus" :disabled="!addProvider" @click="add">{{ $t('settings.fallback.add') }}</UButton>
    </div>
    <p class="hint">{{ $t('settings.fallback.hint') }}</p>
  </div>
</template>

<style scoped>
.fb { margin-top: 12px; }
.fb-head { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; margin-bottom: 8px; }
.fb-list { list-style: none; margin: 0; padding: 0; }
.fb-sort-list { list-style: none; margin: 0; padding: 0; }
/* Standalone row class styles so body-mounted drag ghosts match 1:1. */
.fb-row { display: flex; align-items: center; gap: 10px; padding: 6px 6px 6px 4px; border-top: 1px solid var(--rule); min-height: 40px; background: var(--surface); }
.fb-row.is-sortable { cursor: grab; border-radius: 6px; border: 1px solid transparent; border-top-color: var(--rule); transition: border-color var(--t-fast) var(--ease), background-color var(--t-fast) var(--ease); }
.fb-row.is-sortable:hover { background: color-mix(in srgb, var(--surface-2) 65%, var(--surface)); }
.fb-row.is-sortable:focus-visible { outline: 2px solid var(--primary); outline-offset: -2px; }
.fb-row.is-sortable:active { cursor: grabbing; }
.fb-sort-list .fb-row:last-child { border-bottom: 1px solid var(--rule); }
.fb-grip, .fb-grip-spacer { display: inline-grid; place-items: center; width: 20px; height: 24px; flex: none; color: var(--faint); }
.fb-grip { cursor: grab; touch-action: none; border-radius: 4px; transition: color var(--t-fast) var(--ease), background-color var(--t-fast) var(--ease); }
.fb-row:hover .fb-grip { color: var(--muted); }
.fb-grip:hover { background: var(--surface-2); color: var(--ink-2); }
.fb-empty { margin: 8px 0 0; }
.fb-n { width: 1.5em; text-align: right; color: var(--muted); flex: none; }
.fb-main { flex: 1; min-width: 0; display: flex; flex-wrap: wrap; gap: 2px 8px; align-items: baseline; }
.fb-main .mono { overflow-wrap: anywhere; }
.fb-ico { align-self: center; }
.fb-act { display: flex; gap: 2px; flex: none; }
.fb-add { display: flex; flex-wrap: wrap; gap: 8px; margin-top: 12px; }
.fb-prov { min-width: 190px; width: auto; max-width: 100%; }
.fb-model { flex: 1 1 200px; min-width: 0; }
@media (max-width: 480px) {
  .fb-row { flex-wrap: wrap; }
  .fb-act { margin-left: auto; }
}
@media (pointer: coarse) {
  .fb-grip { min-width: 32px; min-height: 32px; }
  .fb-act :deep(button) { min-width: 44px; min-height: 44px; }
}
</style>
