<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import DOMPurify from 'dompurify'
import type { RemoteStatus } from '../../api/types'
import { api } from '../../api/client'
import { useTrackedJob } from '../../composables/useTrackedJob'
import { reportError } from '../../stores/toasts'
import Disclosure from '../ui/Disclosure.vue'
import CopyButton from '../ui/CopyButton.vue'
import LoadingState from '../ui/LoadingState.vue'

const props = defineProps<{ status: RemoteStatus; kind: 'phone' | 'guest'; phoneNames: string; appQr: string }>()
const emit = defineEmits<{ statusUpdated: [status: RemoteStatus] }>()
const safeAppQr = computed(() =>
  props.appQr ? DOMPurify.sanitize(props.appQr, { USE_PROFILES: { svg: true } }) : '',
)
const ts = computed(() => props.status.tailscale)
async function refresh() {
  try { emit('statusUpdated', await api.remote(true)) } catch (error) { reportError(error) }
}
const setup = useTrackedJob({ onComplete: () => void refresh() })
const funnel = useTrackedJob({ onComplete: () => void refresh() })
const { active: setupActive, job: setupJob, lastStep: setupStep, error: setupError } = setup
const { active: funnelActive, job: funnelJob, lastStep: funnelStep, error: funnelError } = funnel
const checking = ref(false)
const funnelBusy = ref(false)
onMounted(() => {
  setup.attachActive((job) => (job.type as string) === 'tools.tailscale')
  funnel.attachActive((job) => (job.type as string) === 'tools.funnel')
})
async function setupTailscale() {
  try { setup.track(await api.setupTailscale()) } catch (error) { reportError(error) }
}
async function openFunnel() {
  try { funnel.track(await api.openFunnel()) } catch (error) { reportError(error) }
}
async function closeFunnel() {
  funnelBusy.value = true
  try { emit('statusUpdated', await api.closeFunnel()) } catch (error) { reportError(error) } finally { funnelBusy.value = false }
}
async function checkTailscale() {
  checking.value = true
  try { emit('statusUpdated', await api.remote(true)) } catch (error) { reportError(error) } finally { checking.value = false }
}
function selectAll(event: Event) { (event.target as HTMLInputElement).select() }
</script>

<template>
  <Disclosure v-if="ts && kind === 'phone'" class="more" tone="strong" :open="setupActive || !!setupError || undefined">
    <template #label>{{ $t('phone.tsTitle') }}<span v-if="ts.serving" class="small muted"> · {{ $t('phone.tsOn') }}</span></template>
    <div class="ts">
      <p v-if="!ts.serving" class="small muted">{{ $t('phone.tsWhy') }}</p>
      <ol class="steps">
        <li :class="{ done: ts.running }"><UIcon :name="ts.running ? 'i-lucide-circle-check' : 'i-lucide-circle'" class="mark" /><div><strong>{{ $t('phone.tsStepPc') }}</strong><p v-if="ts.running && ts.account" class="small muted">{{ $t('phone.tsSignedInAs', { account: ts.account }) }}</p><p v-else-if="ts.installed && !ts.running" class="small muted">{{ $t('phone.tsInstalledNotSigned') }}</p></div></li>
        <li :class="{ done: ts.serving }"><UIcon :name="ts.serving ? 'i-lucide-circle-check' : 'i-lucide-circle'" class="mark" /><div><strong>{{ $t('phone.tsStepHttps') }}</strong><p v-if="ts.serving" class="small muted mono url">{{ ts.url }}</p></div></li>
        <li :class="{ done: ts.phones.length > 0 }"><UIcon :name="ts.phones.length ? 'i-lucide-circle-check' : 'i-lucide-circle'" class="mark" /><div><strong>{{ $t('phone.tsStepPhone') }}</strong><p v-if="ts.phones.length" class="small muted">{{ phoneNames }}</p><div v-else-if="ts.running" class="phone-app"><!-- eslint-disable-next-line vue/no-v-html -- sanitised with DOMPurify --><div class="qr small-qr" role="img" :aria-label="$t('phone.tsAppQr')" v-html="safeAppQr"></div><p class="small muted">{{ $t('phone.tsPhoneSteps', { account: ts.account || '' }) }}</p></div></div></li>
      </ol>
      <template v-if="!ts.serving">
        <div v-if="setupActive" class="progress small"><LoadingState class="grow" :label="setupStep || $t('phone.tsStarting')" :since="setupJob?.started ?? setupJob?.created" /><UButton color="neutral" variant="ghost" size="xs" @click="setup.cancel().catch(reportError)">{{ $t('common.cancel') }}</UButton></div>
        <template v-else><UAlert v-if="setupError" color="error" icon="i-lucide-circle-alert" role="alert" :description="setupError" /><UButton color="primary" size="sm" icon="i-lucide-wand-sparkles" @click="setupTailscale">{{ setupError ? $t('phone.tsRetry') : $t('phone.tsSetup') }}</UButton><p class="small muted">{{ $t('phone.tsSetupHint') }}</p></template>
        <Disclosure class="manual small" :label="$t('phone.tsManual')"><p>{{ $t('phone.tsRun') }}</p><UInput :model-value="ts.command" readonly class="w-full" :ui="{ base: 'font-mono text-xs pe-10' }" :aria-label="$t('phone.tsRun')" @focus="selectAll"><template #trailing><CopyButton :text="ts.command ?? ''" :aria-label="$t('phone.copy')" size="xs" /></template></UInput><UButton color="neutral" size="xs" icon="i-lucide-refresh-cw" :loading="checking" @click="checkTailscale">{{ $t('phone.checkAgain') }}</UButton></Disclosure>
      </template>
    </div>
  </Disclosure>
  <section v-if="kind === 'guest'" class="funnel-card">
    <template v-if="ts?.funnel"><div class="funnel-row"><div class="grow"><p class="small funnel-title"><UIcon name="i-lucide-globe" class="inline-icon ok-icon" />{{ $t('phone.funnelOn') }}</p><p class="small muted mono url">{{ ts.funnel_url }}</p></div><UButton color="neutral" variant="outline" size="xs" :loading="funnelBusy" @click="closeFunnel">{{ $t('phone.funnelClose') }}</UButton></div></template>
    <template v-else><div class="funnel-row"><p class="small muted grow">{{ $t('phone.funnelWhy') }}</p><UButton v-if="!funnelActive" color="neutral" variant="outline" size="sm" icon="i-lucide-globe" class="shrink-0" @click="openFunnel">{{ $t('phone.funnelOpen') }}</UButton></div><div v-if="funnelActive" class="progress small"><LoadingState class="grow" :label="funnelStep || $t('phone.tsStarting')" :since="funnelJob?.started ?? funnelJob?.created" /><UButton color="neutral" variant="ghost" size="xs" @click="funnel.cancel().catch(reportError)">{{ $t('common.cancel') }}</UButton></div><UAlert v-if="funnelError && !funnelActive" color="error" icon="i-lucide-circle-alert" role="alert" :description="funnelError" /></template>
  </section>
</template>

<style scoped>
.ts { display: grid; gap: 10px; justify-items: start; padding-top: 4px; }
.ts p { margin: 0; }
.steps { list-style: none; margin: 2px 0; padding: 0; display: grid; gap: 10px; width: 100%; }
.steps li { display: flex; gap: 10px; align-items: flex-start; }
.steps .mark { flex: none; width: 18px; height: 18px; margin-top: 2px; color: var(--muted); }
.steps li.done .mark { color: var(--ok); }
.phone-app { display: flex; gap: 12px; align-items: center; margin-top: 6px; flex-wrap: wrap; }
.small-qr { width: 112px; height: 112px; padding: 4px; border: 1px solid var(--rule); border-radius: var(--radius); }
.phone-app p { flex: 1; min-width: 160px; }
.progress { display: flex; align-items: center; gap: 8px; width: 100%; padding: 8px 10px; border: 1px solid var(--rule); border-radius: var(--radius); }
.manual :deep([data-slot="content"]) > div { display: grid; gap: 8px; justify-items: start; }
.funnel-card { display: grid; gap: 10px; padding: 12px 14px; background: var(--surface); border: 1px solid var(--rule); border-radius: var(--radius-l); }
.funnel-card p { margin: 0; }
.funnel-row { display: flex; align-items: center; gap: 12px; flex-wrap: wrap; }
.funnel-title { font-weight: 500; color: var(--ink); display: flex; align-items: center; gap: 6px; }
.ok-icon { color: var(--ok); }
.inline-icon { width: 14px; height: 14px; flex: none; }
.url { overflow-wrap: anywhere; }
.grow { flex: 1; min-width: 0; }
</style>
