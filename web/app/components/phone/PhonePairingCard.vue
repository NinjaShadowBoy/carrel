<script setup lang="ts">
import { computed } from 'vue'
import DOMPurify from 'dompurify'
import CopyButton from '../ui/CopyButton.vue'

const props = defineProps<{
  justPaired: string
  pairUrl: string
  seconds: number
  code: string
  refreshing: boolean
  qrSvg: string
  via: string
  readOnly: boolean
  hasAddress: boolean
  lan: boolean
}>()
const emit = defineEmits<{ pairAnother: []; refresh: [] }>()
const safeQrSvg = computed(() =>
  props.qrSvg ? DOMPurify.sanitize(props.qrSvg, { USE_PROFILES: { svg: true } }) : '',
)
</script>

<template>
  <section v-if="justPaired" class="paired-ok" role="status">
    <UIcon name="i-lucide-circle-check" class="ok" />
    <p class="grow">{{ $t('phone.pairedNow', { name: justPaired }) }}</p>
    <UButton color="neutral" size="sm" @click="emit('pairAnother')">{{ $t('phone.pairAnother') }}</UButton>
  </section>
  <section v-else-if="pairUrl" class="qr-card">
    <div class="qr-frame">
      <!-- eslint-disable-next-line vue/no-v-html -- sanitised with DOMPurify -->
      <div class="qr" role="img" :aria-label="$t('phone.qrLabel')" v-html="safeQrSvg"></div>
    </div>
    <div class="qr-side">
      <p class="lead">{{ $t('phone.scanSimple') }}</p>
      <p v-if="via" class="small muted">{{ via }}</p>
      <p class="small muted">{{ $t('phone.privateLink') }}</p>
      <div class="pair-line">
        <span class="mono">{{ pairUrl }}</span>
        <CopyButton :text="pairUrl" :aria-label="$t('phone.copyLink')" />
      </div>
      <div class="pair-line">
        <strong class="mono">{{ code }}</strong>
        <CopyButton :text="code" :aria-label="$t('phone.copyCode')" />
      </div>
      <span class="small muted">{{ $t('phone.validFor', { time: Math.floor(seconds / 60) + ':' + String(seconds % 60).padStart(2, '0') }) }}</span>
      <UButton class="justify-self-start" variant="outline" color="neutral" size="sm" icon="i-lucide-refresh-cw" :loading="refreshing" @click="emit('refresh')">{{ $t('phone.newCode') }}</UButton>
      <p v-if="readOnly" class="small muted">{{ $t('phone.scopeReadHint') }}</p>
    </div>
  </section>
  <UAlert v-else-if="!hasAddress" color="error" icon="i-lucide-circle-alert" :description="lan ? $t('phone.noAddress') : $t('phone.noAddressLocal')" />
  <UButton v-else :loading="refreshing" @click="emit('refresh')">{{ $t('phone.newCode') }}</UButton>
</template>

<style scoped>
.pair-line { display: flex; align-items: center; gap: 6px; justify-content: space-between; background: var(--surface); border-radius: var(--radius); padding: 5px 8px; min-width: 0; }
.pair-line .mono { user-select: all; overflow-wrap: anywhere; font-size: var(--fs-sm); }
.qr-side { grid-template-columns: minmax(0, 1fr); }
.paired-ok { display: flex; align-items: center; gap: 12px; padding: 14px; background: var(--ok-soft); border: 1px solid color-mix(in srgb, var(--ok) 30%, var(--rule)); border-radius: var(--radius-l); }
.paired-ok p { margin: 0; color: var(--ink); }
.paired-ok .ok { color: var(--ok); width: 20px; height: 20px; flex: none; }
.qr-card { display: flex; gap: 18px; align-items: flex-start; padding: 16px; background: var(--surface-2); border: 1px solid var(--rule); border-radius: var(--radius-l); }
.qr-frame { flex: none; padding: 8px; background: #fff; border: 1px solid var(--rule); border-radius: var(--radius); }
.qr { width: 176px; height: 176px; background: #fff; }
.qr :deep(svg) { width: 100%; height: 100%; display: block; }
.qr-side { flex: 1; min-width: 0; display: grid; gap: 6px; align-content: start; }
.qr-side p { margin: 0; }
.lead { font-weight: 600; color: var(--ink); font-size: var(--fs-ui); }
.grow { flex: 1; min-width: 0; }
@media (max-width: 560px) { .qr-card { flex-direction: column; align-items: center; text-align: left; } .qr-frame { align-self: center; } .qr-side { width: 100%; } }
</style>
