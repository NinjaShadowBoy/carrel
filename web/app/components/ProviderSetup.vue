<script setup lang="ts">
// Every AI provider with its state and the action that gets it working:
// OpenCode is installed by Carrel (free models); the others are installed
// with their own command, then signed in from a terminal Carrel opens.
// With v-model, each row is also the radio that picks the provider Carrel
// uses; a provider that is not installed cannot be picked.
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import AgentCommandsChoice from './AgentCommandsChoice.vue'
import ProviderIcon from './ProviderIcon.vue'
import CopyButton from './ui/CopyButton.vue'
import { api } from '../api/client'
import type { ProviderId, ProviderInfo } from '../api/types'
import { app, loadApp } from '../stores/app'
import { reportError, toast } from '../stores/toasts'
import { installErrorFor, installFree, installStepFor, installingFor, signIn, testProvider, testing, tests, type FreeProvider } from '../stores/aiSetup'

// #slice quotas
import { onMounted, onUnmounted } from 'vue'
import type { QuotaWindow } from '../api/types'
import { onDevice } from '../stores/app'
// #end quotas

const i18n = useI18n()
const { t, te } = i18n
const props = defineProps<{ modelValue?: ProviderId }>()
const emit = defineEmits<{ 'update:modelValue': [ProviderId] }>()
const pick = computed(() => props.modelValue !== undefined)
const providers = computed(() => app.info?.providers ?? [])
// The settings list stays short by default: the most common agents plus
// OpenCode (managed by Carrel). A selected provider is always shown, and
// "show all" reveals the rest.
const POPULAR = new Set(['claude', 'codex', 'cursor', 'copilot'])
const expanded = ref(false)
const visible = computed(() =>
  expanded.value
    ? providers.value
    : providers.value.filter((p) => POPULAR.has(p.id) || p.id === 'opencode' || p.id === props.modelValue),
)
const hiddenCount = computed(() => providers.value.length - visible.value.length)
const free = (p: ProviderInfo) => p.id as FreeProvider
const state = (p: ProviderInfo) => (tests[p.id]?.ok ? 'works' : p.available ? 'installed' : 'missing')
const hasAvailable = computed(() => providers.value.some((p) => p.available))
const removing = ref('')
// #slice quotas
const { locale } = i18n
const quotas = ref<Partial<Record<ProviderId, QuotaWindow[]>>>({})
const quotaLoading = ref(false)
const quotaRefreshing = ref<Partial<Record<ProviderId, boolean>>>({})
const quotaRequested = ref<Partial<Record<ProviderId, boolean>>>({})
const canRefreshQuota = (id: ProviderId) => id === 'codex' || id === 'copilot' || id === 'opencode'
const quotaDate = (seconds: number) => new Intl.DateTimeFormat(locale.value, {
  dateStyle: 'medium',
  timeStyle: 'short',
}).format(new Date(seconds * 1000))
const quotaPct = (value: number) => new Intl.NumberFormat(locale.value, {
  style: 'percent',
  maximumFractionDigits: 1,
}).format(value / 100)

function quotaLabel(window: QuotaWindow) {
  const titleKey = `aiSetup.quota.windows.${window.id}`
  if (!window.name && te(titleKey)) return t(titleKey)
  const minutes = window.duration_minutes
  const period = minutes
    ? minutes % 1440 === 0
      ? t('aiSetup.quota.days', { n: minutes / 1440 })
      : minutes % 60 === 0
        ? t('aiSetup.quota.hours', { n: minutes / 60 })
        : t('aiSetup.quota.minutes', { n: minutes })
    : ''
  return [window.name, period].filter(Boolean).join(' · ') || t('aiSetup.quota.plan')
}

let expiry: ReturnType<typeof setInterval> | undefined
onUnmounted(() => clearInterval(expiry))
onMounted(async () => {
  if (!pick.value || onDevice()) return
  expiry = setInterval(() => {
    const now = Date.now() / 1000
    for (const { id } of providers.value) {
      const windows = quotas.value[id]
      if (windows?.some(w => w.resets_at && w.resets_at <= now)) {
        quotas.value[id] = windows.filter(w => !w.resets_at || w.resets_at > now)
      }
    }
  }, 15_000)
  quotaLoading.value = true
  try {
    quotas.value = await api.providerQuotas()
  } catch (error) {
    reportError(error)
  } finally {
    quotaLoading.value = false
  }
})

async function refreshQuota(id: ProviderId) {
  if (quotaRefreshing.value[id]) return
  quotaRefreshing.value[id] = true
  try {
    if (!canRefreshQuota(id)) {
      quotas.value = await api.providerQuotas()
    } else {
      const live = await api.refreshProviderQuota(id)
      // A local export can still cover this agent without a signed-in CLI.
      quotas.value[id] = live.length ? live : (await api.providerQuotas())[id] ?? []
      quotaRequested.value[id] = true
    }
  } catch (error) {
    reportError(error)
  } finally {
    quotaRefreshing.value[id] = false
  }
}
// #end quotas

async function uninstallManaged(p: ProviderInfo) {
  removing.value = p.id
  try {
    await api.uninstallTool(p.id)
    await loadApp(true)
    toast({ kind: 'ok', title: t('lifecycle.deletedToast', { label: p.name }) })
  } catch (e) {
    reportError(e)
  } finally {
    removing.value = ''
  }
}
</script>

<template>
  <ul class="prov-list" :role="pick ? 'radiogroup' : undefined" :aria-label="pick ? $t('settings.ai') : undefined">
    <li v-for="p in visible" :key="p.id" class="prov" :class="{ pick, on: pick && modelValue === p.id }">
      <input
        v-if="pick"
        :id="`prov-${p.id}`"
        class="prov-radio"
        type="radio"
        name="provider"
        :value="p.id"
        :checked="modelValue === p.id"
        :disabled="!p.available"
        @change="emit('update:modelValue', p.id as ProviderId)"
      />
      <div class="prov-main">
        <p class="prov-name">
          <ProviderIcon :provider="p.id" :size="18" />
          <label v-if="pick" :for="`prov-${p.id}`">{{ p.name }}</label>
          <template v-else>{{ p.name }}</template>
          <span class="prov-status small" :class="`st-${state(p)}`">
            {{ $t(`aiSetup.state.${state(p)}`) }}{{ p.available && p.version ? ` ${p.version}` : '' }}
          </span>
          <span v-if="p.available && p.models?.length" class="small muted num">
            · {{ $t('ux.modelsAvailable', { n: p.models.length }, p.models.length) }}
          </span>
        </p>
        <p v-if="te(`aiSetup.about.${p.id}`)" class="small muted">{{ $t(`aiSetup.about.${p.id}`) }}</p>
        <p v-if="p.managed" class="small muted">{{ $t('aiSetup.managed') }}</p>
        <details v-if="!p.available && p.install_cmd && hasAvailable" class="cmd-fold">
          <summary class="small muted">{{ $t('aiSetup.installCmd') }}</summary>
          <div class="cmd">
            <code>{{ p.install_cmd }}</code>
            <CopyButton :text="p.install_cmd" :label="$t('aiSetup.copy')" size="xs" />
          </div>
        </details>
        <div v-else-if="!p.available && p.install_cmd" class="cmd">
          <code>{{ p.install_cmd }}</code>
          <CopyButton :text="p.install_cmd" :label="$t('aiSetup.copy')" size="xs" />
        </div>
        <template v-if="p.can_install">
          <p v-if="installingFor(free(p))" class="small muted" role="status">{{ installStepFor(free(p)) || $t('aiSetup.starting') }}</p>
          <p v-if="installErrorFor(free(p))" class="small text-error" role="alert">{{ installErrorFor(free(p)) }}</p>
        </template>
        <!-- #slice quotas -->
        <div v-if="pick && (p.available || p.id === 'opencode' || quotas[p.id]?.length) && !onDevice()" class="small muted" aria-live="polite">
          <ul v-if="quotas[p.id]?.length" class="m-0 list-none p-0">
            <li v-for="window in quotas[p.id]" :key="window.id">
              {{ $t('aiSetup.quota.remaining', { name: quotaLabel(window), percent: quotaPct(window.remaining_percent) }) }}
              <span v-if="window.resets_at"> · {{ $t('aiSetup.quota.resets', { at: quotaDate(window.resets_at) }) }}</span>
              <span> · {{ $t('aiSetup.quota.updated', { at: quotaDate(window.observed_at) }) }}</span>
            </li>
          </ul>
          <p v-else-if="!quotaLoading" class="small muted">
            {{ $t(p.id === 'opencode' ? 'aiSetup.quota.goHint' : p.id === 'claude' ? 'aiSetup.quota.claudePending' :
              canRefreshQuota(p.id) && !quotaRequested[p.id] ? 'aiSetup.quota.pending' : 'aiSetup.quota.unavailable') }}
          </p>
        </div>
        <!-- #end quotas -->
        <p v-if="tests[p.id]" class="small" :class="tests[p.id].ok ? 'text-success' : 'text-error'" role="status">
          <template v-if="tests[p.id].ok">{{ $t('aiSetup.works', { model: tests[p.id].model || p.name, s: Math.round(tests[p.id].seconds) }) }}</template>
          <template v-else>{{ tests[p.id].message }}</template>
        </p>
      </div>
      <div class="prov-actions">
        <UButton
          v-if="p.can_install && !p.available"
          color="primary"
          size="sm"
          icon="i-lucide-download"
          :loading="installingFor(free(p))"
          @click="installFree(free(p))"
        >
          {{ $t('aiSetup.installFree') }}
        </UButton>
        <UButton v-if="!p.available && p.doc_url && !p.can_install" size="sm" variant="ghost" :to="p.doc_url" target="_blank" trailing-icon="i-lucide-external-link">
          {{ $t('aiSetup.guide') }}
        </UButton>
        <UButton v-if="p.available && p.login_cmd" size="sm" icon="i-lucide-log-in" @click="signIn(p.id)">{{ $t('aiSetup.signIn') }}</UButton>
        <!-- #slice quotas -->
        <UButton
          v-if="pick && (p.available || p.id === 'opencode' || quotas[p.id]?.length) && !onDevice()"
          size="sm"
          variant="ghost"
          icon="i-lucide-gauge"
          :disabled="quotaLoading"
          :loading="quotaRefreshing[p.id]"
          @click="refreshQuota(p.id)"
        >{{ $t(p.id === 'opencode' ? 'aiSetup.quota.checkGo' : canRefreshQuota(p.id) ? 'aiSetup.quota.check' : 'aiSetup.quota.reload') }}</UButton>
        <!-- #end quotas -->
        <UButton v-if="p.available" size="sm" icon="i-lucide-activity" :loading="testing[p.id]" @click="testProvider(p.id)">
          {{ $t('aiSetup.test') }}
        </UButton>
        <UButton
          v-if="p.available && p.managed"
          size="sm"
          variant="ghost"
          color="neutral"
          icon="i-lucide-trash-2"
          :loading="removing === p.id"
          :aria-label="$t('lifecycle.uninstall')"
          @click="uninstallManaged(p)"
        />
      </div>
    </li>
  </ul>
  <UButton
    v-if="hiddenCount > 0 || expanded"
    class="more-prov"
    variant="ghost"
    color="neutral"
    size="sm"
    :trailing-icon="expanded ? 'i-lucide-chevron-up' : 'i-lucide-chevron-down'"
    @click="expanded = !expanded"
  >
    {{ expanded ? $t('settings.showFewerProviders') : $t('settings.showAllProviders', { n: hiddenCount }) }}
  </UButton>
  <!-- Claude Code checks each command: the learner's one answer about it. -->
  <div v-if="pick && modelValue === 'claude'" class="cmds">
    <AgentCommandsChoice variant="inline" />
  </div>
</template>

<style scoped>
.prov-list { list-style: none; margin: 12px 0 0; padding: 0; }
.more-prov { margin-top: 10px; }
.prov { display: flex; flex-wrap: wrap; gap: 8px 16px; align-items: flex-start; justify-content: space-between; padding: 12px 0; border-top: 1px solid var(--rule); }
.prov:last-child { border-bottom: 1px solid var(--rule); }
/* picker rows: radio, then the text; the chosen one is tinted */
.prov.pick { flex-wrap: nowrap; gap: 12px; padding: 13px 14px; margin: 0; border-radius: var(--radius-l); transition: background-color var(--t-fast) var(--ease); }
.prov.pick:hover:not(.on) { background: color-mix(in srgb, var(--surface-2) 60%, transparent); }
.prov.pick + .prov.pick { border-top-color: var(--rule); }
.prov.on { background: var(--primary-soft); box-shadow: inset 0 0 0 1px var(--primary-line); border-top-color: transparent; }
.prov.on + .prov { border-top-color: transparent; }
.prov.pick .prov-main { display: flex; flex-direction: column; }
.prov.pick .prov-actions { margin-left: auto; }
.prov-radio { flex: none; width: 16px; height: 16px; margin: 3px 0 0; accent-color: var(--primary); cursor: pointer; }
.prov-radio:disabled { cursor: not-allowed; }
.prov-name label { cursor: pointer; }
.prov-radio:disabled ~ .prov-main .prov-name label { cursor: default; }
@media (max-width: 640px) { .prov.pick { flex-wrap: wrap; } .prov.pick .prov-actions { margin-left: 28px; } }
.prov-main { flex: 1 1 280px; min-width: 0; }
.prov-main p { margin: 0 0 2px; }
.prov-name { display: flex; align-items: center; flex-wrap: wrap; gap: 6px 8px; font-weight: 600; }
.prov-status { font-weight: 500; }
.prov-status.st-works { color: var(--ok); }
.prov-status.st-installed { color: var(--muted); }
.prov-status.st-missing { color: var(--warn); }
.prov-actions { display: flex; flex-wrap: wrap; gap: 6px; }
.cmds { margin-top: 14px; }
.cmd-fold { margin-top: 4px; }
.cmd-fold summary { cursor: pointer; user-select: none; }
.cmd { display: flex; flex-wrap: wrap; align-items: center; gap: 4px 8px; margin: 4px 0 0; min-width: 0; }
.cmd code { min-width: 0; max-width: 100%; font: var(--fs-sm) var(--mono); background: var(--surface-2); border-radius: 6px; padding: 3px 8px; overflow-wrap: anywhere; }
</style>
