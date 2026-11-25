<script setup lang="ts">
definePageMeta({ name: 'pair' })
// Phone side of pairing. The PC's QR code opens /#/pair?code=...; redeeming
// the code sets an HttpOnly device cookie, then the app restarts paired.
// On a paired phone the same screen shows the pairing and lets you unpair.
import { computed, ref } from 'vue'
import { useRoute } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { api, ApiError } from '~/api/client'
import { app } from '~/stores/app'
import { confirmDialog } from '~/stores/confirm'
import { installApp, onUnpairedDevice, pwa } from '~/lib/pwa'

const { t } = useI18n()
const route = useRoute()

const code = ref(typeof route.query.code === 'string' ? route.query.code : '')
const fromQr = !!code.value
const name = ref(guessName())
const busy = ref(false)
const error = ref('')
const device = computed(() => app.info?.device ?? null)

function guessName() {
  const ua = navigator.userAgent
  if (/iPhone/.test(ua)) return 'iPhone'
  if (/iPad/.test(ua)) return 'iPad'
  const m = ua.match(/Android [\d.]+; ([^;)]+?)(?: Build|\))/)
  if (m && m[1] !== 'K') return m[1].trim().slice(0, 40)
  if (/Android/.test(ua)) return t('phone.androidPhone')
  return ''
}

/** Restart the app at the library home, now with the device cookie. */
function restart() {
  history.replaceState(null, '', location.pathname + '#/')
  location.reload()
}

/** The code typed, or taken from a whole invite link pasted in the field. */
function codeOf(s: string) {
  const m = /[?&]code=([^&#\s]+)/.exec(s)
  return (m ? decodeURIComponent(m[1]) : s).trim()
}

async function pair() {
  if (!code.value.trim()) return
  busy.value = true
  error.value = ''
  try {
    await api.pair(codeOf(code.value), name.value.trim())
    restart()
  } catch (e) {
    error.value = e instanceof ApiError ? e.message : String(e)
    busy.value = false
  }
}

async function unpair() {
  const ok = await confirmDialog({
    title: t('phone.unpairTitle'),
    description: t('phone.unpairBody'),
    confirmLabel: t('phone.unpair'),
    danger: true,
  })
  if (!ok) return
  try {
    await api.unpair()
    await onUnpairedDevice()
  } finally {
    restart()
  }
}
</script>

<template>
  <div class="page narrow pair-page">
    <template v-if="device">
      <h1>{{ $t('phone.pairedTitle') }}</h1>
      <p>{{ $t('phone.pairedAs', { name: device.name }) }}</p>
      <p class="small muted">
        {{ device.scope === 'guest' ? $t('guest.scopeHint') : device.scope === 'study' ? $t('phone.scopeStudyHint') : $t('phone.scopeReadHint') }}
      </p>
      <div class="row">
        <UButton to="/" color="primary" size="lg">{{ $t('common.backHome') }}</UButton>
        <UButton color="error" variant="outline" size="lg" @click="unpair">{{ $t('phone.unpair') }}</UButton>
      </div>

      <!-- Install as an app: only possible over HTTPS (Tailscale). -->
      <section v-if="!pwa.standalone" class="install">
        <h2>{{ $t('phone.installTitle') }}</h2>
        <template v-if="pwa.prompt">
          <p class="small muted">{{ $t('phone.installHint') }}</p>
          <UButton color="primary" size="lg" icon="i-lucide-download" @click="installApp">{{ $t('phone.install') }}</UButton>
        </template>
        <p v-else-if="pwa.secure && pwa.ios" class="small">{{ $t('phone.installIos') }}</p>
        <p v-else-if="pwa.secure" class="small">{{ $t('phone.installMenu') }}</p>
        <p v-else class="small muted">{{ $t('phone.installNeedsHttps') }}</p>
      </section>
    </template>

    <template v-else>
      <h1>{{ $t('phone.pairTitle') }}</h1>
      <p v-if="!fromQr">{{ $t('phone.scanHint') }}</p>
      <form class="pair-form" @submit.prevent="pair">
        <label v-if="!fromQr" class="field">
          <span class="label">{{ $t('phone.code') }}</span>
          <UInput v-model="code" size="lg" autocomplete="off" autocapitalize="off" spellcheck="false" class="mono" />
        </label>
        <label class="field">
          <span class="label">{{ $t('phone.deviceName') }}</span>
          <UInput v-model="name" size="lg" maxlength="40" :placeholder="$t('phone.deviceNamePlaceholder')" />
          <span class="hint">{{ $t('phone.deviceNameHint') }}</span>
        </label>
        <UAlert v-if="error" color="error" icon="i-lucide-circle-alert" class="my-3.5" role="alert" :description="error" />
        <UButton type="submit" color="primary" size="xl" block :loading="busy" :disabled="!code.trim()">
          {{ $t('phone.connect') }}
        </UButton>
      </form>
    </template>
  </div>
</template>

<style scoped>
.pair-page h1 { margin: 8px 0 12px; }
.pair-form { margin-top: 20px; }
.row { display: flex; flex-wrap: wrap; gap: 10px; margin-top: 20px; }
.install { margin-top: 36px; padding-top: 20px; border-top: 1px solid var(--rule); }
.install h2 { margin: 0 0 8px; font-size: 1.1rem; }
</style>
