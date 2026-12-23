<script setup lang="ts">
import { computed, ref } from 'vue'
import DOMPurify from 'dompurify'
import type { RemoteStatus } from '../../api/types'
import { api } from '../../api/client'
import { reportError } from '../../stores/toasts'
import Disclosure from '../ui/Disclosure.vue'
import CopyButton from '../ui/CopyButton.vue'

const props = defineProps<{ status: RemoteStatus; phoneNames: string; appQr: string }>()
const emit = defineEmits<{ statusUpdated: [status: RemoteStatus] }>()
const safeAppQr = computed(() =>
  props.appQr ? DOMPurify.sanitize(props.appQr, { USE_PROFILES: { svg: true } }) : '',
)
const ts = computed(() => props.status.tailscale)
const checking = ref(false)
async function checkTailscale() {
  checking.value = true
  try { emit('statusUpdated', await api.remote(true)) } catch (error) { reportError(error) } finally { checking.value = false }
}
function selectAll(event: Event) { (event.target as HTMLInputElement).select() }
</script>

<template>
  <Disclosure v-if="ts" class="more" tone="strong">
    <template #label>{{ $t('phone.tsTitle') }}<span v-if="ts.serving" class="small muted"> · {{ $t('phone.tsOn') }}</span></template>
    <div class="ts">
      <p v-if="!ts.serving" class="small muted">{{ $t('phone.tsWhy') }}</p>
      <UButton to="https://tailscale.com/download" target="_blank" rel="noopener noreferrer" color="neutral" variant="outline" size="sm" trailing-icon="i-lucide-external-link">{{ $t('phone.download') }}</UButton>
      <ol class="steps">
        <li :class="{ done: ts.running }"><UIcon :name="ts.running ? 'i-lucide-circle-check' : 'i-lucide-circle'" class="mark" /><div><strong>{{ $t('phone.tsStepPc') }}</strong><p v-if="ts.running && ts.account" class="small muted">{{ $t('phone.tsSignedInAs', { account: ts.account }) }}</p><p v-else-if="ts.installed && !ts.running" class="small muted">{{ $t('phone.tsInstalledNotSigned') }}</p></div></li>
        <li :class="{ done: ts.serving }"><UIcon :name="ts.serving ? 'i-lucide-circle-check' : 'i-lucide-circle'" class="mark" /><div><strong>{{ $t('phone.tsStepHttps') }}</strong><p v-if="ts.serving" class="small muted mono url">{{ ts.url }}</p></div></li>
        <li :class="{ done: ts.phones.length > 0 }"><UIcon :name="ts.phones.length ? 'i-lucide-circle-check' : 'i-lucide-circle'" class="mark" /><div><strong>{{ $t('phone.tsStepPhone') }}</strong><p v-if="ts.phones.length" class="small muted">{{ phoneNames }}</p><div v-else-if="ts.running" class="phone-app"><!-- eslint-disable-next-line vue/no-v-html -- sanitised with DOMPurify --><div class="qr small-qr" role="img" :aria-label="$t('phone.tsAppQr')" v-html="safeAppQr"></div><p class="small muted">{{ $t('phone.tsPhoneSteps', { account: ts.account || '' }) }}</p></div></div></li>
      </ol>
      <div v-if="!ts.serving && ts.running" class="manual small">
        <p>{{ $t('phone.tsRun') }}</p>
        <UInput v-if="ts.command" :model-value="ts.command" readonly class="w-full" :ui="{ base: 'font-mono text-xs pe-10' }" :aria-label="$t('phone.tsRun')" @focus="selectAll">
          <template #trailing><CopyButton :text="ts.command ?? ''" :aria-label="$t('phone.copy')" size="xs" /></template>
        </UInput>
      </div>
      <UButton color="neutral" size="xs" icon="i-lucide-refresh-cw" :loading="checking" @click="checkTailscale">{{ $t('phone.checkAgain') }}</UButton>
    </div>
  </Disclosure>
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
.manual { display: grid; gap: 8px; justify-items: start; width: 100%; }
.url { overflow-wrap: anywhere; }
</style>
