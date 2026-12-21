<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import CarrelSegmented from '~/components/ui/CarrelSegmented.vue'
import CopyButton from '~/components/ui/CopyButton.vue'
import Disclosure from '~/components/ui/Disclosure.vue'
import TechIcon from '~/components/TechIcon.vue'
import type { PresetInfo, SandboxReason, SandboxStatus } from '~/api/types'

type HostOs = 'linux' | 'macos' | 'windows'
interface CmdLine { label: string; cmd?: string; href?: string; hint?: string }

const DEFAULT_PRESETS = ['python', 'sql', 'c-gcc', 'rust', 'java-jdk', 'elixir']
const props = defineProps<{ sandbox?: SandboxStatus; enabled: boolean; pullingPreset: string; rechecking: boolean }>()
const emit = defineEmits<{ recheck: []; pull: [preset: string] }>()
const { t } = useI18n()

function detectOs(backendOs?: SandboxStatus['os']): HostOs {
  if (backendOs === 'linux' || backendOs === 'macos' || backendOs === 'windows') return backendOs
  if (typeof navigator === 'undefined') return 'linux'
  const ua = navigator.userAgent.toLowerCase()
  return ua.includes('win') ? 'windows' : ua.includes('mac') ? 'macos' : 'linux'
}
const activeOs = ref<HostOs>(detectOs(props.sandbox?.os))
watch(() => props.sandbox?.os, (os) => {
  if (os === 'linux' || os === 'macos' || os === 'windows') activeOs.value = os
})
const osItems = computed(() => (['linux', 'macos', 'windows'] as const).map((v) => ({ label: t(`settings.sandbox.os.${v}`), value: v })))
const runtimeName = computed(() => (props.sandbox?.runtime ? props.sandbox.runtime[0]!.toUpperCase() + props.sandbox.runtime.slice(1) : ''))

const reason = computed<SandboxReason>(() => {
  const sb = props.sandbox
  if (sb?.reason) return sb.reason
  if (sb?.available && sb.daemon_running) return sb.cached_presets?.length ? 'ready' : 'no_images_cached'
  if (sb?.runtime && !sb.daemon_running) return 'daemon_stopped'
  return !sb?.runtime ? 'not_installed' : 'error'
})
const showGuideExpanded = computed(() => ['not_installed', 'daemon_stopped', 'permission_denied'].includes(reason.value))

const statusMeta = computed<{ color: 'success' | 'warning' | 'error' | 'info'; icon: string; title: string; body: string }>(() => {
  const rt = runtimeName.value || 'Runtime'
  switch (reason.value) {
    case 'ready':
      return { color: 'success', icon: 'i-lucide-circle-check', title: t('settings.sandbox.statusReady', { runtime: rt, count: props.sandbox?.cached_presets?.length ?? 0 }), body: '' }
    case 'daemon_stopped':
      return { color: 'warning', icon: 'i-lucide-box', title: t('settings.sandbox.statusDaemonStoppedTitle', { runtime: rt }), body: t('settings.sandbox.statusDaemonStoppedBody') }
    case 'permission_denied':
      return { color: 'error', icon: 'i-lucide-shield-alert', title: t('settings.sandbox.statusPermissionTitle', { runtime: rt }), body: t('settings.sandbox.statusPermissionBody') }
    case 'no_images_cached':
      return { color: 'info', icon: 'i-lucide-download', title: t('settings.sandbox.statusNoImagesTitle'), body: t('settings.sandbox.statusNoImagesBody') }
    case 'error':
      return { color: 'error', icon: 'i-lucide-circle-alert', title: t('settings.sandbox.statusErrorTitle'), body: t('settings.sandbox.statusErrorBody') }
    default:
      return { color: 'warning', icon: 'i-lucide-box', title: t('settings.sandbox.statusNotInstalledTitle'), body: t('settings.sandbox.statusNotInstalledBody') }
  }
})

const quickCmd = computed<{ label: string; cmd: string } | null>(() => {
  const rt = (props.sandbox?.runtime ?? '').toLowerCase()
  const os = activeOs.value
  if (reason.value === 'daemon_stopped') {
    const cmd = rt === 'kiri' ? 'kiri setup' : rt === 'podman' ? (os === 'linux' ? 'systemctl --user start podman.socket' : 'podman machine start') : rt === 'docker' ? (os === 'linux' ? 'sudo systemctl start docker' : 'open -a Docker') : os === 'macos' ? 'podman machine start' : 'kiri setup'
    return { label: t('settings.sandbox.startCmd'), cmd }
  }
  if (reason.value === 'permission_denied') {
    const cmd = rt === 'kiri' ? 'kiri setup' : rt === 'podman' ? 'podman system info' : 'sudo usermod -aG docker $USER'
    return { label: t('settings.sandbox.permissionCmd'), cmd }
  }
  return null
})

const runtimeGuides = computed(() => {
  const os = activeOs.value
  const kiriCmds: CmdLine[] = os === 'windows'
    ? [{ label: t('settings.sandbox.installCmd'), href: 'https://runkiri.com', hint: t('settings.sandbox.rtKiriWindows') }]
    : [
        ...(os === 'macos' ? [{ label: t('settings.sandbox.installCmd'), cmd: 'brew install --cask libracoder/kiri/kiri' }, { label: t('settings.sandbox.altInstallCmd'), cmd: 'curl -fsSL https://runkiri.com/install.sh | bash' }] : [{ label: t('settings.sandbox.installCmd'), cmd: 'curl -fsSL https://runkiri.com/install.sh | bash' }]),
        { label: t('settings.sandbox.rtKiriStart'), cmd: 'kiri setup' },
        { label: t('settings.sandbox.rtKiriVerify'), cmd: 'docker --context kiri info' },
      ]
  const podmanCmds: CmdLine[] = [{ label: t('settings.sandbox.installCmd'), cmd: os === 'linux' ? 'sudo apt install podman' : os === 'macos' ? 'brew install podman && podman machine init && podman machine start' : 'winget install RedHat.Podman' }]
  const dockerCmds: CmdLine[] = [os === 'linux'
    ? { label: t('settings.sandbox.installCmd'), href: 'https://docs.docker.com/engine/install/', hint: t('settings.sandbox.rtDockerInstallLinux') }
    : { label: t('settings.sandbox.installCmd'), href: 'https://docs.docker.com/desktop/', hint: t('settings.sandbox.rtDockerDesktop') }]
  return [
    { id: 'kiri', name: t('settings.sandbox.rtKiri'), badge: t('settings.sandbox.rtKiriBadge'), desc: t('settings.sandbox.rtKiriDesc'), cmds: kiriCmds },
    { id: 'podman', name: t('settings.sandbox.rtPodman'), badge: t('settings.sandbox.rtPodmanBadge'), desc: t('settings.sandbox.rtPodmanDesc'), cmds: podmanCmds },
    { id: 'docker', name: t('settings.sandbox.rtDocker'), badge: t('settings.sandbox.rtDockerBadge'), desc: t('settings.sandbox.rtDockerDesc'), cmds: dockerCmds },
  ]
})

const presetList = computed<PresetInfo[]>(() => {
  if (props.sandbox?.preset_details?.length) return props.sandbox.preset_details
  const ids = props.sandbox?.presets?.length ? props.sandbox.presets : DEFAULT_PRESETS
  const cached = new Set(props.sandbox?.cached_presets ?? [])
  return ids.map((id) => ({ id, label: id, image: '', approx_mb: 0, tier: 1, cached: cached.has(id), memory_mb: 0, timeout_secs: 0 }))
})
const labelById = computed(() => new Map(presetList.value.map((p) => [p.id, p.label])))
const presetGroups = computed(() => {
  const t1 = presetList.value.filter((p) => (p.tier || 1) === 1)
  const t2 = presetList.value.filter((p) => (p.tier || 1) > 1)
  return t2.length ? [{ key: 't1', title: t('settings.sandbox.tier1'), items: t1 }, { key: 't2', title: t('settings.sandbox.tier2'), items: t2 }] : [{ key: 'all', title: '', items: presetList.value }]
})
const sharedLabel = (id?: string | null) => (id ? (labelById.value.get(id) ?? id) : '')
const isCached = (p: PresetInfo) => p.cached || !!props.sandbox?.cached_presets?.includes(p.id)
</script>

<template>
  <div class="sb-guide">
    <UAlert v-if="enabled && !sandbox?.available" color="warning" icon="i-lucide-triangle-alert" :title="$t('settings.sandbox.enabledButUnavailableTitle')" :description="$t('settings.sandbox.enabledButUnavailableBody')" />

    <div class="sb-status" :class="`tone-${statusMeta.color}`" role="status">
      <div class="sb-status-head">
        <UIcon :name="statusMeta.icon" class="sb-status-ico size-4 shrink-0" aria-hidden="true" />
        <div class="sb-status-copy">
          <strong class="sb-status-title">{{ statusMeta.title }}</strong>
          <p v-if="statusMeta.body" class="sb-status-body">{{ statusMeta.body }}</p>
        </div>
        <UButton size="xs" variant="outline" color="neutral" icon="i-lucide-refresh-cw" :loading="rechecking" @click="emit('recheck')">
          {{ rechecking ? $t('settings.sandbox.rechecking') : $t('settings.sandbox.recheck') }}
        </UButton>
      </div>
      <div v-if="quickCmd" class="sb-cmd-row">
        <span class="sb-cmd-lbl">{{ quickCmd.label }}</span>
        <code class="sb-code">{{ quickCmd.cmd }}</code>
        <CopyButton :text="quickCmd.cmd" size="xs" />
      </div>
      <pre v-if="sandbox?.error_detail && (reason === 'permission_denied' || reason === 'error')" class="sb-err">{{ sandbox.error_detail }}</pre>
      <div v-if="sandbox?.detected_runtimes?.length" class="sb-detected">
        <span>{{ $t('settings.sandbox.detected') }}:</span>
        <UBadge v-for="rt in sandbox.detected_runtimes" :key="`${rt.name}-${rt.context ?? ''}`" :color="rt.daemon_running ? 'success' : 'warning'" variant="soft" size="xs">
          {{ rt.name }}<template v-if="rt.context"> ({{ rt.context }})</template>
        </UBadge>
      </div>
    </div>

    <component :is="showGuideExpanded ? 'div' : Disclosure" v-bind="showGuideExpanded ? { class: 'sb-install' } : { label: $t('settings.sandbox.setupGuide'), block: true }">
      <div class="sb-install" :class="{ 'mt-2': !showGuideExpanded }">
        <div class="sb-install-head">
          <span v-if="showGuideExpanded" class="label m-0">{{ $t('settings.sandbox.setupGuide') }}</span>
          <CarrelSegmented v-model="activeOs" :items="osItems" size="xs" :aria-label="$t('settings.sandbox.setupGuide')" />
        </div>
        <div class="sb-rt-grid">
          <article v-for="rt in runtimeGuides" :key="rt.id" class="sb-rt-card" :class="{ rec: rt.id === 'kiri' }">
            <div class="sb-rt-head">
              <TechIcon v-if="rt.id === 'kiri'" tech="kiri" :size="18" />
              <UIcon v-else name="i-lucide-box" class="size-4 shrink-0 muted" aria-hidden="true" />
              <strong>{{ rt.name }}</strong>
              <UBadge :color="rt.id === 'kiri' ? 'primary' : 'neutral'" variant="soft" size="xs">{{ rt.badge }}</UBadge>
            </div>
            <p class="sb-rt-desc">{{ rt.desc }}</p>
            <div v-for="(line, idx) in rt.cmds" :key="idx" class="sb-cmd-row">
              <span class="sb-cmd-lbl">{{ line.label }}</span>
              <template v-if="line.cmd">
                <code class="sb-code">{{ line.cmd }}</code>
                <CopyButton :text="line.cmd" size="xs" />
              </template>
              <template v-else-if="line.href">
                <span class="sb-cmd-hint">{{ line.hint }}</span>
                <UButton :href="line.href" target="_blank" rel="noopener noreferrer" size="xs" variant="link" icon="i-lucide-external-link">{{ $t('settings.sandbox.openDocs') }}</UButton>
              </template>
            </div>
          </article>
        </div>
      </div>
    </component>

    <div class="sb-presets">
      <span class="label m-0">{{ $t('settings.sandbox.presets') }}</span>
      <div v-for="grp in presetGroups" :key="grp.key" class="sb-grp">
        <span v-if="grp.title" class="sb-grp-title">{{ grp.title }}</span>
        <ul class="sb-preset-grid">
          <li v-for="p in grp.items" :key="p.id" class="sb-preset-card">
            <div class="sb-preset-main">
              <TechIcon :tech="p.id" :size="20" />
              <div class="sb-preset-info">
                <div class="sb-preset-top">
                  <span class="sb-preset-name">{{ p.label }}</span>
                  <span v-if="p.approx_mb > 0" class="sb-meta">{{ $t('settings.sandbox.approxMb', { mb: p.approx_mb }) }}</span>
                  <UBadge v-if="p.shared_with" color="neutral" variant="outline" size="xs">{{ $t('settings.sandbox.sharedWith', { name: sharedLabel(p.shared_with) }) }}</UBadge>
                </div>
                <span v-if="p.image" class="sb-image mono">{{ p.image }}</span>
                <span v-if="p.note" class="sb-note">{{ p.note }}</span>
              </div>
            </div>
            <div class="sb-preset-acts">
              <UBadge v-if="isCached(p)" color="success" variant="soft" size="xs"><UIcon name="i-lucide-check" class="size-3 mr-0.5" aria-hidden="true" />{{ $t('settings.sandbox.cached') }}</UBadge>
              <UButton size="xs" :variant="isCached(p) ? 'ghost' : 'outline'" color="neutral" icon="i-lucide-download" :loading="pullingPreset === p.id" :disabled="!sandbox?.daemon_running || (!!pullingPreset && pullingPreset !== p.id)" @click="emit('pull', p.id)">
                {{ pullingPreset === p.id ? $t('settings.sandbox.pulling') : $t('settings.sandbox.pull') }}
              </UButton>
            </div>
          </li>
        </ul>
      </div>
    </div>
  </div>
</template>

<style scoped>
.sb-guide { display: grid; gap: 14px; }
.sb-status { display: grid; gap: 10px; padding: 12px 14px; border: 1px solid var(--rule); border-radius: var(--radius); background: var(--surface); }
.sb-status.tone-success { border-color: color-mix(in srgb, var(--ok) 35%, var(--rule)); background: color-mix(in srgb, var(--ok-soft) 50%, var(--surface)); }
.sb-status.tone-warning { border-color: color-mix(in srgb, var(--warn) 35%, var(--rule)); background: color-mix(in srgb, var(--warn-soft) 45%, var(--surface)); }
.sb-status.tone-error { border-color: color-mix(in srgb, var(--bad) 35%, var(--rule)); background: color-mix(in srgb, var(--bad-soft) 45%, var(--surface)); }
.sb-status.tone-info { border-color: color-mix(in srgb, var(--primary) 35%, var(--rule)); background: color-mix(in srgb, var(--primary-soft) 45%, var(--surface)); }
.sb-status-head { display: flex; align-items: flex-start; gap: 10px; flex-wrap: wrap; }
.sb-status-ico { margin-top: 2px; color: var(--ink-2); }
.sb-status-copy { flex: 1; min-width: 180px; display: grid; gap: 2px; }
.sb-status-title { font: 600 var(--fs-sm)/1.35 var(--sans); color: var(--ink); }
.sb-status-body, .sb-rt-desc { margin: 0; font: 400 var(--fs-xs)/1.45 var(--sans); color: var(--muted); }
.sb-err { margin: 0; padding: 6px 8px; border: 1px solid color-mix(in srgb, var(--bad) 35%, var(--rule)); border-radius: var(--radius-s); background: var(--surface-2); color: var(--bad); font: 400 var(--fs-xs)/1.45 var(--mono); white-space: pre-wrap; overflow-wrap: anywhere; }
.sb-detected { display: flex; align-items: center; flex-wrap: wrap; gap: 6px; font: 500 var(--fs-xs)/1.2 var(--sans); color: var(--muted); }
.sb-install, .sb-presets, .sb-grp { display: grid; gap: 8px; }
.sb-install-head { display: flex; align-items: center; justify-content: space-between; flex-wrap: wrap; gap: 8px; }
.sb-rt-grid { display: grid; gap: 10px; grid-template-columns: repeat(auto-fit, minmax(min(100%, 260px), 1fr)); }
.sb-rt-card { display: grid; gap: 8px; align-content: start; padding: 12px; border: 1px solid var(--rule); border-radius: var(--radius); background: var(--surface); }
.sb-rt-card.rec { border-color: var(--primary-line); background: color-mix(in srgb, var(--primary-soft) 25%, var(--surface)); }
.sb-rt-head { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; font: 600 var(--fs-sm)/1.2 var(--sans); color: var(--ink); }
.sb-cmd-row { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; padding: 4px 8px; border: 1px solid var(--rule); border-radius: var(--radius-s); background: var(--surface-2); }
.sb-cmd-lbl { font: 600 var(--fs-xs)/1.2 var(--sans); color: var(--muted); flex: none; }
.sb-code { flex: 1; min-width: 0; font: 400 var(--fs-xs)/1.4 var(--mono); color: var(--ink); overflow-wrap: anywhere; user-select: all; }
.sb-cmd-hint { flex: 1; min-width: 140px; font: 400 var(--fs-xs)/1.4 var(--sans); color: var(--ink-2); }
.sb-grp-title { font: 600 var(--fs-xs)/1.2 var(--sans); color: var(--muted); text-transform: uppercase; letter-spacing: 0.04em; }
.sb-preset-grid { list-style: none; padding: 0; margin: 0; display: grid; gap: 8px; grid-template-columns: repeat(auto-fit, minmax(min(100%, 290px), 1fr)); }
.sb-preset-card { display: flex; align-items: center; justify-content: space-between; flex-wrap: wrap; gap: 10px; padding: 10px 12px; border: 1px solid var(--rule); border-radius: var(--radius); background: var(--surface); }
.sb-preset-main { display: flex; align-items: flex-start; gap: 10px; min-width: 0; flex: 1; }
.sb-preset-info { display: grid; gap: 2px; min-width: 0; }
.sb-preset-top { display: flex; align-items: center; flex-wrap: wrap; gap: 6px; }
.sb-preset-name { font: 600 var(--fs-sm)/1.2 var(--sans); color: var(--ink); }
.sb-meta, .sb-image { font: 500 var(--fs-xs)/1.2 var(--sans); color: var(--muted); overflow-wrap: anywhere; }
.sb-image { font-family: var(--mono); font-weight: 400; }
.sb-note { font: 400 var(--fs-xs)/1.35 var(--sans); color: var(--ink-2); }
.sb-preset-acts { display: inline-flex; align-items: center; gap: 6px; margin-left: auto; }
</style>
