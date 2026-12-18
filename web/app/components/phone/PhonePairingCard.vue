<script setup lang="ts">
import { computed } from 'vue'
import DOMPurify from 'dompurify'
import CopyButton from '../ui/CopyButton.vue'
import LoadingState from '../ui/LoadingState.vue'

const props = defineProps<{
  justPaired: string
  pairUrl: string
  qrSvg: string
  via: string
  kind: 'phone' | 'guest'
  readOnly: boolean
  inviting: boolean
  inviteLink: string
  hasAddress: boolean
  lan: boolean
}>()
const emit = defineEmits<{ pairAnother: []; copyInvite: []; selectAll: [event: Event] }>()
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
      <p v-if="kind === 'guest'" class="small muted">{{ $t('phone.guestQrHint') }}</p>
      <p v-else-if="readOnly" class="small muted">{{ $t('phone.scopeReadHint') }}</p>
      <div class="link-box">
        <div class="link-actions">
          <UButton color="neutral" variant="outline" size="sm" icon="i-lucide-link" :loading="inviting" @click="emit('copyInvite')">{{ $t('phone.copyLink') }}</UButton>
        </div>
        <p class="small muted">{{ $t('phone.linkHint') }}</p>
        <UInput v-if="inviteLink" :model-value="inviteLink" readonly class="w-full" :ui="{ base: 'font-mono text-xs pe-10' }" :aria-label="$t('phone.linkLabel')" @focus="emit('selectAll', $event)" @click="emit('selectAll', $event)">
          <template #trailing><CopyButton :text="inviteLink" :aria-label="$t('phone.copy')" size="xs" /></template>
        </UInput>
      </div>
    </div>
  </section>
  <UAlert v-else-if="!hasAddress" color="error" icon="i-lucide-circle-alert" :description="lan ? $t('phone.noAddress') : $t('phone.noAddressLocal')" />
  <div v-else class="loading-wrap"><LoadingState :label="$t('common.loading')" /></div>
</template>

<style scoped>
.loading-wrap { padding: 12px 0; }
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
.link-box { display: grid; gap: 6px; margin-top: 8px; padding-top: 10px; border-top: 1px solid var(--rule); min-width: 0; }
.link-actions { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
.link-box :deep(input) { min-width: 0; }
.grow { flex: 1; min-width: 0; }
@media (max-width: 560px) { .qr-card { flex-direction: column; align-items: center; text-align: left; } .qr-frame { align-self: center; } .qr-side { width: 100%; } }
</style>
