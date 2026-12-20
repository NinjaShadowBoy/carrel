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
import ProviderIcon from './ProviderIcon.vue'
import CarrelSegmented from './ui/CarrelSegmented.vue'
import { reportError } from '../stores/toasts'

const { t } = useI18n()
const s = computed(() => app.info?.settings)
const routing = computed(() => app.info?.routing)
const providers = computed(() => app.info?.providers ?? [])
const tier = ref<Tier>('balanced')
const tierItems = computed(() => (routing.value?.tiers ?? []).map((tr) => ({ label: t(`settings.tier.${tr}`), value: tr })))

const custom = computed(() => (s.value?.fallbacks?.[tier.value]?.length ?? 0) > 0)
// Automatic steps follow the model of each provider and size, so they are
// shown (and copied) with model "".
const steps = computed<FallbackStep[]>(() =>
  custom.value
    ? s.value!.fallbacks![tier.value]!
    : (routing.value?.default_fallbacks[tier.value] ?? []).map((st) => ({ provider: st.provider, model: '' })),
)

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
  const list = [...steps.value]
  const j = i + d
  if (j < 0 || j >= list.length) return
  ;[list[i], list[j]] = [list[j], list[i]]
  void save(list)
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
const providerItems = computed(() => providers.value.map((p) => ({ label: p.name, value: p.id as ProviderId })))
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
    <ol class="fb-list">
      <li class="fb-row first">
        <span class="fb-n num">1</span>
        <span class="fb-main">
          <ProviderIcon :provider="s!.provider" class="fb-ico" />
          <b>{{ $t('settings.fallback.chosen', { name: nameOf(s!.provider) }) }}</b>
        </span>
      </li>
      <li v-for="(st, i) in steps" :key="st.provider + '|' + st.model" class="fb-row" :class="{ off: !info(st.provider)?.available }">
        <span class="fb-n num">{{ i + 2 }}</span>
        <span class="fb-main">
          <ProviderIcon :provider="st.provider" class="fb-ico" />
          <b>{{ nameOf(st.provider) }}</b>
          <span class="mono small muted">{{ modelOf(st) }}</span>
          <span v-if="!info(st.provider)?.available" class="small muted">· {{ $t('settings.fallback.notInstalled') }}</span>
          <span v-else-if="st.provider === s!.provider" class="small muted">· {{ $t('settings.fallback.same') }}</span>
        </span>
        <span class="fb-act">
          <UButton size="xs" variant="ghost" icon="i-lucide-arrow-up" :disabled="i === 0" :aria-label="$t('settings.fallback.up')" @click="move(i, -1)" />
          <UButton size="xs" variant="ghost" icon="i-lucide-arrow-down" :disabled="i === steps.length - 1" :aria-label="$t('settings.fallback.down')" @click="move(i, 1)" />
          <UButton size="xs" variant="ghost" icon="i-lucide-x" :disabled="steps.length === 1" :aria-label="$t('settings.fallback.remove')" @click="remove(i)" />
        </span>
      </li>
    </ol>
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
.fb-row { display: flex; align-items: center; gap: 10px; padding: 6px 0; border-top: 1px solid var(--rule); min-height: 40px; }
.fb-row:last-child { border-bottom: 1px solid var(--rule); }
.fb-row.off .fb-main { opacity: 0.6; }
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
  .fb-act :deep(button) { min-width: 44px; min-height: 44px; }
}
</style>
