<script setup lang="ts">
definePageMeta({ name: 'settings' })
import { computed, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from '@ui-sdk/vue/collapsible'
import CarrelSegmented from '~/components/ui/CarrelSegmented.vue'
import JobButton from '~/components/JobButton.vue'
import ProviderSetup from '~/components/ProviderSetup.vue'
import FallbackChain from '~/components/FallbackChain.vue'
import ProviderIcon from '~/components/ProviderIcon.vue'
import TechIcon from '~/components/TechIcon.vue'
import { api } from '~/api/client'
import type { Settings, Tier, UsageReport } from '~/api/types'
import { app, loadApp, saveSettings, useAppStore } from '~/stores/app'
import { useDataCacheStore } from '~/stores/cache'
import { useQuitApp } from '~/composables/useQuitApp'
import { useTrackedJob } from '~/composables/useTrackedJob'
import { confirmDialog } from '~/stores/confirm'
import { reportError, toast } from '~/stores/toasts'
import { applyAccent } from '~/lib/color'
import { fmtUsage } from '~/lib/format'
import { whatsNewOpen } from '~/stores/whatsnew'

const { t, te } = useI18n()
const appStore = useAppStore()
const cache = useDataCacheStore()
const { quitting, quitRequested, quitApp } = useQuitApp()
applyAccent(null)
onMounted(() => {
  // Render instantly from Pinia state; only probe CLI providers automatically when app info is missing.
  if (!app.info) void refreshProviders()
  void loadUsage()
})
// POST /tools/*/install return Jobs tracked by id.
const { job: d2Job, track: trackD2Job } = useTrackedJob({ onComplete: () => void loadApp(true) })
const { job: pdfJob, track: trackPdfJob } = useTrackedJob({ onComplete: () => void loadApp(true) })

const s = computed(() => app.info?.settings)
const provider = computed(() => app.info?.providers.find((p) => p.id === s.value?.provider))
const model = ref(app.info?.settings.model ?? '')
const httpEndpoint = ref(app.info?.settings.http_endpoint ?? '')
const httpApiKey = ref('')
const httpModel = ref(app.info?.settings.http_model ?? '')
const httpHasKey = computed(() =>
  !!(s.value?.http_has_key || app.info?.providers.find((p) => p.id === 'http')?.has_key),
)
const HTTP_PRESETS = [
  { key: 'ollama', url: 'http://127.0.0.1:11434/v1' },
  { key: 'lmstudio', url: 'http://127.0.0.1:1234/v1' },
] as const

// All models a provider CLI offers, grouped by provider prefix (the
// back end lists free OpenCode models first, so that group leads).
function modelItemsFor(providerId: string) {
  const p = app.info?.providers.find((x) => x.id === providerId)
  const groups: { label: string; items: string[] }[] = []
  const byLabel = new Map<string, string[]>()
  for (const m of p?.models ?? []) {
    const g = m.includes('/') ? m.slice(0, m.indexOf('/')) : ''
    let items = byLabel.get(g)
    if (!items) {
      items = []
      byLabel.set(g, items)
      groups.push({ label: g, items })
    }
    items.push(m)
  }
  if (groups.length === 1 && !groups[0]!.label) return groups[0]!.items
  return groups.map((gr) => (gr.label ? [{ type: 'label' as const, label: gr.label }, ...gr.items] : gr.items))
}
const modelItems = computed(() => modelItemsFor(provider.value?.id ?? ''))
const loadingModelsFor = (providerId: string) =>
  (refreshing.value || app.loading) && !(app.info?.providers.find((x) => x.id === providerId)?.models.length)

function pickModel(v: string) {
  model.value = v
  commitModel()
}
async function set<K extends keyof Settings>(k: K, v: Settings[K]) {
  try {
    await saveSettings({ [k]: v } as Partial<Settings>)
  } catch (e) {
    reportError(e, t('settings.saveFailed'))
  }
}
async function installD2() {
  try {
    const j = await api.installD2()
    trackD2Job(j)
  } catch (e) {
    reportError(e)
  }
}
async function installPdf() {
  try {
    const j = await api.installPdf()
    trackPdfJob(j)
  } catch (e) {
    reportError(e)
  }
}
const uninstalling = ref('')
async function uninstallTool(name: 'd2' | 'pdf') {
  uninstalling.value = name
  try {
    await api.uninstallTool(name)
    await loadApp(true)
    toast({ kind: 'ok', title: t('lifecycle.deletedToast', { label: name }) })
  } catch (e) {
    reportError(e)
  } finally {
    uninstalling.value = ''
  }
}

const DEFAULT_SANDBOX_PRESETS = ['python', 'sql', 'c-gcc', 'rust', 'java-jdk', 'elixir']
const sandbox = computed(() => app.info?.tools?.sandbox)
const sandboxPresets = computed(() =>
  sandbox.value?.presets?.length ? sandbox.value.presets : DEFAULT_SANDBOX_PRESETS,
)
const sandboxRuntimeLabel = computed(() => {
  const sb = sandbox.value
  if (!sb?.runtime) return t('settings.sandbox.notInstalled')
  const name = sb.runtime.charAt(0).toUpperCase() + sb.runtime.slice(1)
  return sb.daemon_running ? name : `${name} · ${t('settings.sandbox.daemonStopped')}`
})
const sandboxRuntimeColor = computed<'success' | 'warning' | 'neutral'>(() => {
  const sb = sandbox.value
  if (sb?.available && sb.daemon_running) return 'success'
  if (sb?.runtime && !sb.daemon_running) return 'warning'
  return 'neutral'
})
const isPresetCached = (preset: string) => !!sandbox.value?.cached_presets?.includes(preset)
const pullingPreset = ref('')
async function pullPreset(preset: string) {
  if (pullingPreset.value) return
  pullingPreset.value = preset
  try {
    await api.pullSandboxPreset(preset)
    await loadApp(true)
    toast({ kind: 'ok', title: t('settings.sandbox.pulledToast', { preset }) })
  } catch (e) {
    reportError(e, t('settings.sandbox.pullFailed', { preset }))
  } finally {
    pullingPreset.value = ''
  }
}
async function resetAllSettings() {
  const ok = await confirmDialog({
    title: t('lifecycle.confirmResetSettings'),
    confirmLabel: t('lifecycle.resetSettings'),
    danger: true,
  })
  if (!ok) return
  try {
    await api.resetSettings()
    await loadApp(false)
    toast({ kind: 'ok', title: t('lifecycle.deletedToast', { label: t('settings.title') }) })
  } catch (e) {
    reportError(e)
  }
}
function commitModel() {
  if (model.value.trim() !== (s.value?.model ?? '')) void set('model', model.value.trim())
}

const refreshing = ref(false)
async function refreshProviders() {
  refreshing.value = true
  try {
    await loadApp(true)
  } catch (e) {
    reportError(e)
  } finally {
    refreshing.value = false
  }
}
const uiLangItems = computed(() => (['fr', 'en'] as const).map((l) => ({ label: t(`lang.${l}`), value: l })))
const themeItems = computed(() => (['system', 'light', 'dark'] as const).map((th) => ({ label: t(`settings.themes.${th}`), value: th })))

// ---------------------------------------------------------------- model routing
const routing = computed(() => app.info?.routing)
const oneModel = ref(!!app.info?.settings.model)
watch(
  () => s.value?.model,
  (m) => {
    model.value = m ?? ''
    if (m) oneModel.value = true
  },
)
watch(
  () => [s.value?.http_endpoint, s.value?.http_model] as const,
  ([ep, mod]) => {
    httpEndpoint.value = ep ?? ''
    httpModel.value = mod ?? ''
  },
)
function applyHttpPreset(url: string) {
  httpEndpoint.value = url
  void set('http_endpoint', url)
}
function commitHttpEndpoint() {
  const v = httpEndpoint.value.trim()
  if (v !== (s.value?.http_endpoint ?? '')) void set('http_endpoint', v)
}
async function commitHttpApiKey() {
  const v = httpApiKey.value.trim()
  if (!v) return
  try {
    await saveSettings({ http_api_key: v })
    httpApiKey.value = ''
  } catch (e) {
    reportError(e, t('settings.saveFailed'))
  }
}
function clearHttpApiKey() {
  httpApiKey.value = ''
  void set('http_api_key', '')
}
function commitHttpModel() {
  const v = httpModel.value.trim()
  if (v !== (s.value?.http_model ?? '')) void set('http_model', v)
}
function setRouting(one: boolean) {
  oneModel.value = one
  if (!one && s.value?.model) {
    model.value = ''
    void set('model', '')
  }
}
const routingItems = computed(() => [
  { label: t('settings.routeAuto'), description: t('settings.routeAutoHint'), value: 'auto' },
  { label: t('settings.routeOne'), description: t('settings.routeOneHint'), value: 'one' },
])
// Most frequent tasks first; unknown (newer) job types at the end.
const JOB_ORDER = ['thread.answer', 'exam.grade', 'materials.classify', 'materials.digest', 'lesson.create', 'course.plan', 'bank.build', 'bank.extend',
  'lesson.translate', 'reference.create', 'resources.find', 'diagram.redraw']
const jobTypes = computed(() =>
  Object.keys(routing.value?.job_tiers ?? {}).sort(
    (a, b) => (JOB_ORDER.indexOf(a) + 1 || 99) - (JOB_ORDER.indexOf(b) + 1 || 99),
  ),
)
const jobLabel = (job: string) => {
  const k = `settings.jobType.${job.replace(/\./g, '_')}`
  if (te(k)) return t(k)
  return job
    .split('.')
    .filter(Boolean)
    .map((p) => {
      const w = p.replace(/[_-]+/g, ' ').trim()
      return w ? w[0]!.toUpperCase() + w.slice(1) : ''
    })
    .filter(Boolean)
    .join(' · ')
}
const tierOf = (job: string): Tier => s.value?.tiers?.[job] ?? routing.value!.job_tiers[job]
const tierItems = computed(() => (routing.value?.tiers ?? []).map((tr) => ({ label: t(`settings.tier.${tr}`), value: tr })))
function setTier(job: string, tier: Tier) {
  // the default tier is stored as "" so a later change of default applies
  void set('tiers', { [job]: tier === routing.value?.job_tiers[job] ? '' : tier } as Settings['tiers'])
}
const prov = computed(() => s.value?.provider ?? 'claude')
const tierProvider = (tier: Tier): Settings['provider'] =>
  (s.value?.tier_providers?.[tier] || prov.value) as Settings['provider']
const tierDefault = (tier: Tier) => {
  const p = tierProvider(tier)
  const m = routing.value?.tier_models[p]?.[tier]
  if (m) return m
  if (p === 'codex') return t('settings.codexTier', { effort: routing.value?.codex_effort[tier] ?? '' })
  return t('settings.fallback.cliDefault')
}
const tierModel = (tier: Tier) => {
  const p = tierProvider(tier)
  return s.value?.tier_models?.[p]?.[tier] || tierDefault(tier)
}
function setTierModel(tier: Tier, v: string) {
  const p = tierProvider(tier)
  const cur = { ...(s.value?.tier_models?.[p] ?? {}) }
  cur[tier] = v.trim()
  void set('tier_models', { [p]: cur } as Settings['tier_models'])
}

// Which provider executes each task size (main = the main AI).
// SelectItem rejects an empty value; map the explicit sentinel back to the
// settings representation (no provider override) when the user selects it.
const MAIN_PROVIDER = '__carrel_main__'
const runWithItems = computed(() => [
  { label: `${t('settings.runWith.main')} (${provName(prov.value)})`, value: MAIN_PROVIDER },
  ...(app.info?.providers ?? []).map((p) => ({ label: p.name, value: p.id })),
])
function setTierProvider(tier: Tier, v: string) {
  const cur: Settings['tier_providers'] = { ...(s.value?.tier_providers ?? {}) }
  if (v === MAIN_PROVIDER) v = ''
  if (v) cur[tier] = v
  else delete cur[tier]
  void set('tier_providers', cur)
}

// Token usage (GET /api/usage); SWR-cached so revisiting Settings is instant.
const usageReport = ref<UsageReport | null>(cache.peek<UsageReport>('analytics:settings-usage'))
async function loadUsage() {
  try {
    usageReport.value = await cache.swr('analytics:settings-usage', () => api.usage(), { ttlMs: 60_000 }, (next) => {
      usageReport.value = next
    })
  } catch {
    if (!usageReport.value) usageReport.value = null
  }
}
const usageRows = computed(() => {
  const r = usageReport.value
  if (!r || !r.total.jobs) return null
  return { total: r.total, jobs: r.total.jobs, providers: Object.entries(r.by_provider), types: Object.entries(r.by_type) }
})
const provName = (id: string) => app.info?.providers.find((p) => p.id === id)?.name ?? id
const sections = computed(() => [
  { id: 'sec-appearance', label: t('settings.appearance') },
  { id: 'sec-ai', label: t('settings.ai') },
  ...(routing.value ? [{ id: 'sec-models', label: t('settings.models') }] : []),
  { id: 'sec-jobs', label: t('settings.jobs') },
  ...(!appStore.onDevice ? [{ id: 'sec-sandbox', label: t('settings.sandbox.title') }] : []),
  { id: 'sec-tools', label: t('ux.localTools') },
  { id: 'sec-library', label: t('settings.library') },
  { id: 'sec-app', label: t('settings.application') },
])
const jumpTo = (id: string) => document.getElementById(id)?.scrollIntoView({ behavior: 'smooth', block: 'start' })
</script>

<template>
  <div class="page mid settings">
    <header class="s-head">
      <h1>{{ $t('settings.title') }}</h1>
      <p v-if="app.info" class="small muted">
        Carrel <span class="num">{{ app.info.version }}</span> ·
        <UButton variant="link" size="xs" class="p-0" @click="whatsNewOpen = true">{{ $t('whatsNew.link') }}</UButton>
      </p>
    </header>

    <template v-if="s">
      <nav class="sec-nav" :aria-label="$t('settings.title')">
        <button v-for="sec in sections" :key="sec.id" type="button" @click="jumpTo(sec.id)">{{ sec.label }}</button>
      </nav>

      <section id="sec-appearance" class="grp">
        <h2 class="h">{{ $t('settings.appearance') }}</h2>
        <div class="line">
          <span id="ui-l" class="label">{{ $t('settings.uiLang') }}</span>
          <CarrelSegmented
            :model-value="s.ui_lang"
            :items="uiLangItems"
            size="xs"
            aria-labelledby="ui-l"
            @update:model-value="set('ui_lang', $event as Settings['ui_lang'])"
          />
        </div>
        <div class="line">
          <span id="th-l" class="label">{{ $t('settings.theme') }}</span>
          <CarrelSegmented
            :model-value="s.theme"
            :items="themeItems"
            size="xs"
            aria-labelledby="th-l"
            @update:model-value="set('theme', $event as Settings['theme'])"
          />
        </div>
      </section>

      <section id="sec-ai" class="grp">
        <div class="h-row">
          <h2 class="h">{{ $t('settings.ai') }}</h2>
          <UButton size="xs" variant="outline" icon="i-lucide-refresh-cw" :loading="refreshing" @click="refreshProviders">{{ $t('aiSetup.recheck') }}</UButton>
        </div>
        <p class="small muted">{{ $t('settings.aiHint') }}</p>
        <ProviderSetup :model-value="s.provider" @update:model-value="set('provider', $event)" />

        <Collapsible :default-open="s.provider === 'http' || !!s.http_endpoint" class="adv-collapse mt-4">
          <CollapsibleTrigger class="adv-trigger">
            <span class="http-trig-label">
              <ProviderIcon provider="http" :size="15" />
              <span>{{ $t('settings.http.title') }}</span>
            </span>
            <UIcon name="i-lucide-chevron-down" class="adv-chev size-4" aria-hidden="true" />
          </CollapsibleTrigger>
          <CollapsiblePanel class="adv-panel">
            <p class="small muted mt-3 mb-2">{{ $t('settings.http.hint') }}</p>
            <div class="http-presets" role="group" :aria-label="$t('settings.http.presets')">
              <UButton
                v-for="preset in HTTP_PRESETS"
                :key="preset.key"
                size="xs"
                :variant="httpEndpoint.trim() === preset.url ? 'solid' : 'outline'"
                :color="httpEndpoint.trim() === preset.url ? 'primary' : 'neutral'"
                @click="applyHttpPreset(preset.url)"
              >
                {{ $t(`settings.http.preset.${preset.key}`) }}
              </UButton>
            </div>
            <div class="http-grid">
              <label class="field">
                <span class="label">{{ $t('settings.http.endpoint') }}</span>
                <UInput
                  v-model="httpEndpoint"
                  class="w-full"
                  :placeholder="$t('settings.http.endpointPh')"
                  @blur="commitHttpEndpoint"
                  @keydown.enter="commitHttpEndpoint"
                />
              </label>
              <label class="field">
                <span class="label">{{ $t('settings.http.model') }}</span>
                <UInput
                  v-model="httpModel"
                  class="w-full"
                  :placeholder="$t('settings.http.modelPh')"
                  @blur="commitHttpModel"
                  @keydown.enter="commitHttpModel"
                />
              </label>
              <label class="field http-key">
                <span class="label http-key-label">
                  <span>{{ $t('settings.http.apiKey') }}</span>
                  <UBadge v-if="httpHasKey" color="success" variant="soft" size="xs">{{ $t('settings.http.apiKeySaved') }}</UBadge>
                </span>
                <div class="http-key-row">
                  <UInput v-model="httpApiKey" type="password" autocomplete="off" class="min-w-0 flex-1 basis-48" :placeholder="httpHasKey ? $t('settings.http.apiKeySavedPh') : $t('settings.http.apiKeyPh')" @blur="commitHttpApiKey" @keydown.enter="commitHttpApiKey" />
                  <UButton v-if="httpHasKey" size="sm" variant="ghost" color="neutral" icon="i-lucide-trash-2" @click="clearHttpApiKey">{{ $t('settings.http.apiKeyClear') }}</UButton>
                </div>
              </label>
            </div>
          </CollapsiblePanel>
        </Collapsible>
      </section>

      <section v-if="routing" id="sec-models" class="grp">
        <h2 class="h">{{ $t('settings.models') }}</h2>
        <p class="small muted">{{ $t('settings.modelsHint') }}</p>
        <URadioGroup
          name="routing"
          variant="card"
          class="route-pick"
          :ui="{ fieldset: 'grid gap-2.5 sm:grid-cols-2' }"
          :model-value="oneModel ? 'one' : 'auto'"
          :items="routingItems"
          @update:model-value="setRouting($event === 'one')"
        />

        <label v-if="oneModel" class="field" style="margin-top: 16px">
          <span class="label">{{ $t('settings.model') }}</span>
          <USelectMenu
            :model-value="model"
            :items="modelItems"
            :loading="loadingModelsFor(s.provider)"
            create-item
            class="w-full"
            :placeholder="$t('settings.modelPh')"
            @update:model-value="pickModel(String($event ?? ''))"
            @create="pickModel"
          >
            <template #leading><ProviderIcon :provider="s.provider" :size="15" /></template>
            <template #item-leading><ProviderIcon :provider="s.provider" :size="14" /></template>
          </USelectMenu>
          <span class="hint">{{ $t('settings.modelHint') }}</span>
        </label>

        <Collapsible v-else class="adv-collapse mt-4">
          <CollapsibleTrigger class="adv-trigger">
            <span>{{ $t('ux.advancedAi') }}</span>
            <UIcon name="i-lucide-chevron-down" class="adv-chev size-4" aria-hidden="true" />
          </CollapsibleTrigger>
          <CollapsiblePanel class="adv-panel">
            <div class="table-scroll routes">
              <table class="w-full text-sm">
                <thead>
                  <tr>
                    <th class="px-2 py-2 text-left text-xs font-medium text-muted">{{ $t('settings.task') }}</th>
                    <th class="w-px px-2 py-2 text-left text-xs font-medium text-muted">{{ $t('settings.tierCol') }}</th>
                    <th class="px-2 py-2 text-left text-xs font-medium text-muted">{{ $t('settings.modelCol') }}</th>
                  </tr>
                </thead>
                <tbody>
                  <tr v-for="job in jobTypes" :key="job">
                    <td class="px-2 py-2">{{ jobLabel(job) }}</td>
                    <td class="w-px whitespace-nowrap px-2 py-2">
                      <CarrelSegmented
                        :model-value="tierOf(job)"
                        :items="tierItems"
                        size="xs"
                        :aria-label="jobLabel(job)"
                        @update:model-value="setTier(job, $event as Tier)"
                      />
                    </td>
                    <td class="mono small muted px-2 py-2">
                      <span class="route-model">
                        <ProviderIcon :provider="tierProvider(tierOf(job))" :size="14" />
                        <span>{{ tierModel(tierOf(job)) }}</span>
                      </span>
                    </td>
                  </tr>
                </tbody>
              </table>
            </div>
            <h3 class="sub">{{ $t('settings.tierModels') }}</h3>
            <div class="tier-cards">
              <div v-for="tr in routing.tiers" :key="tr" class="tier-card">
                <div class="tier-card-head">
                  <span class="tier-name">{{ $t(`settings.tier.${tr}`) }}</span>
                  <span v-if="s.tier_providers?.[tr]" class="small muted">
                    {{ provName(s.tier_providers[tr]!) }}
                  </span>
                </div>
                <div class="tier-card-grid">
                  <label class="field">
                    <span class="label">{{ $t('settings.runWith.label') }}</span>
                    <USelect
                      :model-value="s.tier_providers?.[tr] || MAIN_PROVIDER"
                      :items="runWithItems"
                      class="w-full"
                      :aria-label="`${$t('settings.runWith.label')} · ${$t(`settings.tier.${tr}`)}`"
                      @update:model-value="setTierProvider(tr, String($event ?? ''))"
                    >
                      <template #leading><ProviderIcon :provider="tierProvider(tr)" :size="15" /></template>
                      <template #item-leading="{ item }">
                        <ProviderIcon :provider="item.value === MAIN_PROVIDER ? prov : String(item.value)" :size="14" />
                      </template>
                    </USelect>
                  </label>
                  <label class="field">
                    <span class="label">{{ $t('settings.modelCol') }}</span>
                    <USelectMenu
                      :model-value="s.tier_models?.[tierProvider(tr)]?.[tr] || undefined"
                      :items="modelItemsFor(tierProvider(tr))"
                      :loading="loadingModelsFor(tierProvider(tr))"
                      create-item
                      :clear="{ 'aria-label': $t('settings.useDefault') }"
                      class="w-full"
                      :placeholder="tierDefault(tr)"
                      @update:model-value="setTierModel(tr, String($event ?? ''))"
                      @create="setTierModel(tr, $event)"
                    >
                      <template #leading><ProviderIcon :provider="tierProvider(tr)" :size="15" /></template>
                      <template #item-leading><ProviderIcon :provider="tierProvider(tr)" :size="14" /></template>
                    </USelectMenu>
                  </label>
                </div>
              </div>
            </div>
            <p class="hint">{{ $t('settings.runWith.hint') }} {{ $t('settings.tierModelsHint') }}</p>

            <h3 class="sub">{{ $t('settings.fallback.title') }}</h3>
            <USwitch
              :model-value="!s.no_fallbacks"
              :label="$t('settings.fallback.on')"
              :description="$t('settings.fallback.onHint')"
              @update:model-value="set('no_fallbacks', !$event)"
            />
            <FallbackChain v-if="!s.no_fallbacks" />
          </CollapsiblePanel>
        </Collapsible>

        <div v-if="usageRows" class="usage-link">
          <span class="small muted">{{ $t('settings.usage.tasks', usageRows.jobs) }} · {{ fmtUsage(usageRows.total) }}</span>
          <UButton to="/analytics" size="xs" variant="outline" icon="i-lucide-bar-chart-2">
            {{ $t('ux.viewAnalytics') }}
          </UButton>
        </div>
      </section>

      <section id="sec-jobs" class="grp">
        <h2 class="h">{{ $t('settings.jobs') }}</h2>
        <div class="switches">
          <USwitch
            :model-value="!s.manual_materials"
            :label="$t('settings.manualMaterials')"
            :description="$t('settings.manualMaterialsHint')"
            @update:model-value="set('manual_materials', !$event)"
          />
          <USwitch
            :model-value="s.auto_grade"
            :label="$t('settings.autoGrade')"
            :description="$t('settings.autoGradeHint')"
            @update:model-value="set('auto_grade', $event)"
          />
        </div>
        <label class="field parallel-field">
          <span class="label">{{ $t('settings.parallel') }}</span>
          <UInputNumber
            :model-value="s.max_parallel_jobs"
            :min="1"
            :max="8"
            class="parallel"
            @update:model-value="set('max_parallel_jobs', Math.max(1, Number($event) || 1))"
          />
          <span class="hint">{{ $t('settings.parallelHint') }}</span>
        </label>
      </section>

      <section v-if="!appStore.onDevice" id="sec-sandbox" class="grp">
        <div class="h-row">
          <h2 class="h mb-0">{{ $t('settings.sandbox.title') }}</h2>
          <UBadge :color="sandboxRuntimeColor" variant="soft" size="sm">
            {{ sandboxRuntimeLabel }}
          </UBadge>
        </div>
        <div class="switches mt-3">
          <USwitch
            :model-value="!!s.practical_runner_enabled"
            :label="$t('settings.sandbox.toggle')"
            :description="$t('settings.sandbox.toggleHint')"
            @update:model-value="set('practical_runner_enabled', $event)"
          />
        </div>
        <div class="sandbox-presets mt-4">
          <span class="label">{{ $t('settings.sandbox.presets') }}</span>
          <ul class="preset-grid">
            <li v-for="preset in sandboxPresets" :key="preset" class="preset-card">
              <span class="preset-label">
                <TechIcon :tech="preset" :size="18" />
                <span class="preset-name mono">{{ preset }}</span>
              </span>
              <span class="preset-acts">
                <UBadge v-if="isPresetCached(preset)" color="success" variant="soft" size="xs">
                  <UIcon name="i-lucide-check" class="size-3 mr-0.5" aria-hidden="true" />
                  {{ $t('settings.sandbox.cached') }}
                </UBadge>
                <UButton size="xs" :variant="isPresetCached(preset) ? 'ghost' : 'outline'" color="neutral" icon="i-lucide-download" :loading="pullingPreset === preset" :disabled="!sandbox?.daemon_running || (!!pullingPreset && pullingPreset !== preset)" @click="pullPreset(preset)">{{ pullingPreset === preset ? $t('settings.sandbox.pulling') : $t('settings.sandbox.pull') }}</UButton>
              </span>
            </li>
          </ul>
        </div>
      </section>

      <section id="sec-tools" class="grp">
        <Collapsible class="adv-collapse">
          <CollapsibleTrigger class="adv-trigger">
            <span>{{ $t('ux.localTools') }}</span>
            <UIcon name="i-lucide-chevron-down" class="adv-chev size-4" aria-hidden="true" />
          </CollapsibleTrigger>
          <CollapsiblePanel class="adv-panel">
            <ul class="reqs mt-3">
              <template v-if="app.info!.tools">
                <li>
                  <b>D2</b>
                  <UBadge :color="app.info!.tools.d2.installed ? 'success' : 'warning'" variant="soft" size="sm">
                    {{ app.info!.tools.d2.installed ? $t('settings.ok') : $t('settings.missing') }}<template v-if="app.info!.tools.d2.version"> · {{ app.info!.tools.d2.version }}</template>
                  </UBadge>
                  <JobButton v-if="!app.info!.tools.d2.installed" class="req-action" :job="d2Job" :label="$t('settings.installD2')" :running-label="$t('settings.installing')" variant="small" icon="download" @start="installD2" />
                  <UButton v-else-if="app.info!.tools.d2.managed" class="req-action" size="xs" variant="ghost" color="neutral" icon="i-lucide-trash-2" :loading="uninstalling === 'd2'" @click="uninstallTool('d2')">{{ $t('lifecycle.uninstall') }}</UButton>
                </li>
                <li>
                  <b>{{ $t('settings.pdfTools') }}</b>
                  <UBadge :color="app.info!.tools.pdf.installed ? 'success' : 'warning'" variant="soft" size="sm">
                    {{ app.info!.tools.pdf.installed ? $t('settings.ok') : $t('settings.missing') }}<template v-if="app.info!.tools.pdf.backend && app.info!.tools.pdf.backend !== 'none'"> · {{ app.info!.tools.pdf.backend }}<template v-if="app.info!.tools.pdf.version"> {{ app.info!.tools.pdf.version }}</template></template>
                  </UBadge>
                  <JobButton v-if="!app.info!.tools.pdf.installed && app.info!.tools.pdf.auto_installable" class="req-action" :job="pdfJob" :label="$t('settings.installPdf')" :running-label="$t('settings.installing')" variant="small" icon="download" @start="installPdf" />
                  <UButton v-else-if="app.info!.tools.pdf.installed && app.info!.tools.pdf.managed" class="req-action" size="xs" variant="ghost" color="neutral" icon="i-lucide-trash-2" :loading="uninstalling === 'pdf'" @click="uninstallTool('pdf')">{{ $t('lifecycle.uninstall') }}</UButton>
                  <span v-else-if="!app.info!.tools.pdf.installed && app.info!.tools.pdf.hint" class="req-hint small muted">{{ app.info!.tools.pdf.hint }}</span>
                </li>
              </template>
            </ul>
            <p class="small muted mb-0">{{ $t('settings.diagramsHint') }}</p>
          </CollapsiblePanel>
        </Collapsible>
      </section>

      <section id="sec-library" class="grp">
        <h2 class="h">{{ $t('settings.library') }}</h2>
        <p v-if="app.info!.library"><b class="serif">{{ app.info!.library.name }}</b><br /><span class="mono small muted [overflow-wrap:anywhere]">{{ app.info!.library.path }}</span></p>
        <p v-else class="muted">{{ $t('settings.noLibrary') }}</p>
        <div class="row">
          <UButton to="/library" icon="i-lucide-library">{{ $t('settings.switchLibrary') }}</UButton>
          <UButton variant="ghost" color="neutral" icon="i-lucide-rotate-ccw" @click="resetAllSettings">
            {{ $t('lifecycle.resetSettings') }}
          </UButton>
        </div>
      </section>

      <section id="sec-app" class="grp">
        <h2 class="h">{{ $t('settings.application') }}</h2>
        <p class="small muted">{{ $t('settings.quitHint') }}</p>
        <div class="row">
          <UButton color="error" variant="outline" icon="i-lucide-power" :loading="quitting" @click="quitApp">
            {{ $t('settings.quit') }}
          </UButton>
        </div>
        <p v-if="quitRequested" class="small" role="status">{{ $t('settings.quitting') }}</p>
      </section>
    </template>
    <UAlert v-else-if="app.error" color="error" icon="i-lucide-circle-alert" class="my-3.5" :description="app.error" />
  </div>
</template>

<style scoped>
.s-head { margin: 18px 0 18px; }
.sec-nav { display: flex; gap: 6px; overflow-x: auto; scrollbar-width: none; padding: 2px 0 14px; margin: 0 0 16px; border-bottom: 1px solid var(--rule); }
.sec-nav button { flex: none; padding: 6px 12px; border: 1px solid var(--rule); border-radius: 999px; background: var(--surface); color: var(--ink-2); font: 500 var(--fs-sm)/1.2 var(--sans); cursor: pointer; white-space: nowrap; transition: background-color var(--t-fast), border-color var(--t-fast), color var(--t-fast); }
.sec-nav button:hover, .sec-nav button:focus-visible { border-color: var(--primary-line); background: var(--primary-soft); color: var(--primary); }
.grp { padding: 4px 0 20px; border-bottom: 1px solid var(--rule); margin-bottom: 20px; scroll-margin-top: calc(var(--header-h) + 16px); }
.grp:last-child { border-bottom: 0; }
.h { font-size: 1.3rem; margin: 0 0 12px; }
.line { display: flex; align-items: center; gap: 14px; flex-wrap: wrap; margin: 10px 0; }
.line .label { margin: 0; min-width: 150px; }
.switches { display: grid; gap: 20px; }
.parallel-field { margin-top: 24px; }
.parallel { width: 120px; }
.reqs { list-style: none; padding: 0; margin: 0 0 12px; display: grid; gap: 12px; }
.reqs li { display: flex; gap: 4px 8px; align-items: center; flex-wrap: wrap; min-height: 28px; }
.req-hint { flex-basis: 100%; }
.req-action { margin-left: auto; }
.sandbox-presets { display: grid; gap: 8px; }
.preset-grid { list-style: none; padding: 0; margin: 0; display: grid; gap: 8px; grid-template-columns: repeat(auto-fit, minmax(min(100%, 240px), 1fr)); }
.preset-card { display: flex; align-items: center; justify-content: space-between; flex-wrap: wrap; gap: 8px; padding: 8px 12px; border: 1px solid var(--rule); border-radius: var(--radius); background: var(--surface); }
.preset-label { display: inline-flex; align-items: center; gap: 8px; min-width: 0; }
.preset-name { font-size: var(--fs-sm); font-weight: 600; color: var(--ink); }
.preset-acts { display: inline-flex; align-items: center; gap: 6px; }
.route-pick { margin-top: 12px; }
/* the provider list ends the AI group: its closing rule would double the group divider */
.grp :deep(.prov-list .prov:last-child) { border-bottom: 0; }
.routes { margin-top: 16px; }
.routes td { vertical-align: middle; }
.route-model { display: inline-flex; align-items: center; gap: 6px; }
.sub { font-size: var(--fs-ui); margin: 20px 0 10px; }
.tier-cards { display: grid; gap: 10px; }
.tier-card { padding: 12px 14px; border: 1px solid var(--rule); border-radius: var(--radius-xl); background: var(--surface); }
.tier-card-head { display: flex; align-items: center; justify-content: space-between; flex-wrap: wrap; gap: 8px; margin-bottom: 8px; }
.tier-name { font-weight: 600; font-size: var(--fs-ui); }
.tier-card-grid { display: grid; gap: 10px 12px; grid-template-columns: repeat(auto-fit, minmax(min(100%, 240px), 1fr)); }
.tier-card-grid .field { margin-bottom: 0; }
.h-row { display: flex; align-items: center; justify-content: space-between; flex-wrap: wrap; gap: 8px 12px; margin-bottom: 8px; }
.h-row .h { margin-bottom: 0; }
.http-trig-label { display: inline-flex; align-items: center; gap: 8px; }
.http-presets { display: flex; flex-wrap: wrap; gap: 6px; margin-bottom: 12px; }
.http-grid { display: grid; gap: 10px 12px; grid-template-columns: repeat(auto-fit, minmax(min(100%, 220px), 1fr)); }
.http-grid .field { margin-bottom: 0; }
.http-key { grid-column: 1 / -1; }
.http-key-label { display: inline-flex; align-items: center; flex-wrap: wrap; gap: 8px; }
.http-key-row { display: flex; align-items: center; flex-wrap: wrap; gap: 8px; }
.adv-collapse { border: 1px solid var(--rule); border-radius: var(--radius-xl); background: var(--surface); box-shadow: var(--shadow-xs); overflow: hidden; }
.adv-trigger {
  width: 100%; display: flex; align-items: center; justify-content: space-between; gap: 10px;
  padding: 13px 16px; border: 0; background: transparent; color: var(--ink);
  font: 600 var(--fs-ui)/1.3 var(--sans); cursor: pointer; text-align: left;
  transition: background-color var(--t-fast);
}
.adv-trigger:hover { background: var(--surface-2); }
.adv-chev { color: var(--muted); transition: transform var(--t) var(--ease); }
.adv-trigger[data-open] .adv-chev { transform: rotate(180deg); }
.adv-panel { padding: 0 16px 16px; border-top: 1px solid var(--rule); }
.usage-link {
  margin-top: 14px; display: flex; align-items: center; justify-content: space-between; gap: 12px; flex-wrap: wrap;
  padding: 12px 16px; border: 1px solid var(--rule); border-radius: var(--radius-xl); background: var(--surface); box-shadow: var(--shadow-xs);
}
@media (pointer: coarse) { .sec-nav button { min-height: 44px; padding: 8px 14px; } }
@media (max-width: 640px) {
  .s-head { margin: 12px 0 16px; }
  .grp { padding-bottom: 16px; margin-bottom: 16px; }
  .line { align-items: flex-start; flex-direction: column; gap: 8px; }
  .line .label { min-width: 0; }
  .h-row { gap: 8px 12px; align-items: flex-start; }
  .routes { overflow-x: auto; }
}
</style>
