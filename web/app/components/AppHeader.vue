<script setup lang="ts">
import { computed, defineAsyncComponent, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRoute } from 'vue-router'
import Icon from './Icon.vue'
import { app, onDevice, isGuest, aiLeft, saveSettings } from '../stores/app'
import { reportError } from '../stores/toasts'
import { net } from '../api/client'
import { wasPairedDevice } from '../lib/pwa'

const pairedBefore = wasPairedDevice()

// Loaded on first open: it carries the QR encoder.
const PhoneAccess = defineAsyncComponent(() => import('./PhoneAccess.vue'))
const ReportDialog = defineAsyncComponent(() => import('./ReportDialog.vue'))
const phoneOpen = ref(false)
const phoneMounted = ref(false)
watch(phoneOpen, (o) => o && (phoneMounted.value = true))
const reportMounted = ref(false)
watch(reportOpen, (o) => o && (reportMounted.value = true))
import { activeJobs, drawerOpen, sse } from '../stores/jobs'
import { library } from '../stores/library'
import { openReport, reportOpen } from '../stores/report'
import { useUiStore } from '../stores/ui'

const { t } = useI18n()
const route = useRoute()
const uiStore = useUiStore()
const courseId = computed(() => (typeof route.params.id === 'string' ? route.params.id : null))
const course = computed(() => library.cards.find((c) => c.id === courseId.value))
const running = computed(() => activeJobs.value.length)

// The header keeps the guest's remaining AI in view; it only changes on reload.
const guestLabel = computed(() => {
  const n = aiLeft()
  return n ? t('guest.aiLeft', { n }, n) : t('guest.aiNone')
})

const themeLabel = computed(() => (app.dark ? t('settings.themes.toLight') : t('settings.themes.toDark')))
async function toggleTheme() {
  try {
    await saveSettings({ theme: app.dark ? 'light' : 'dark' })
  } catch (e) {
    reportError(e, t('settings.saveFailed'))
  }
}
</script>

<template>
  <header class="app-header noprint">
    <div class="bar-inner">
      <RouterLink to="/" class="brand" :aria-label="$t('app.home')">
        <span class="mark" aria-hidden="true"><Icon name="logo" /></span>
        <span class="word">Carrel</span>
      </RouterLink>

      <nav class="crumbs" :aria-label="$t('app.breadcrumb')">
        <template v-if="app.info?.library">
          <span class="sep" aria-hidden="true">/</span>
          <RouterLink to="/" class="crumb lib">{{ app.info.library.name }}</RouterLink>
        </template>
        <template v-if="courseId">
          <span class="sep" aria-hidden="true">/</span>
          <RouterLink :to="{ name: 'learn', params: { id: courseId } }" class="crumb course">
            <span class="dot" aria-hidden="true"></span>
            <span class="crumb-text">{{ course?.short || course?.title || courseId }}</span>
          </RouterLink>
        </template>
      </nav>

      <div id="header-extra" class="extra"></div>

      <UBadge v-if="net.offline" color="warning" class="offline" role="status">{{ $t('offline.badge') }}</UBadge>
      <UBadge v-else-if="sse.everConnected && !sse.connected" color="warning" class="offline" role="status">
        {{ $t('app.offline') }}
      </UBadge>
      <UBadge v-if="isGuest()" color="neutral" class="offline" role="status" :title="$t('guest.intro')">
        {{ $t('guest.badge') }} · {{ guestLabel }}
      </UBadge>

      <!-- An unpaired phone, or a phone whose PC is unreachable: no controls. -->
      <template v-if="!app.unpaired && !(pairedBefore && !app.info)">
      <UButton
        class="cmd-btn"
        variant="outline"
        color="neutral"
        size="xs"
        icon="i-lucide-search"
        :aria-label="$t('command.title')"
        @click="uiStore.commandPaletteOpen = true"
      >
        <span class="cmd-btn-label">{{ $t('command.trigger') }}</span>
        <kbd class="cmd-btn-kbd">Ctrl+K</kbd>
      </UButton>
      <UButton
        class="jobs-btn"
        variant="ghost"
        color="neutral"
        :icon="running ? undefined : 'i-lucide-activity'"
        :aria-expanded="drawerOpen"
        aria-controls="jobs-drawer"
        :aria-label="running ? $t('jobs.buttonRunning', { n: running }) : $t('jobs.button')"
        @click="drawerOpen = !drawerOpen"
      >
        <span v-if="running" class="spin" aria-hidden="true"></span>
        <span class="jobs-label">{{ $t('jobs.short') }}</span>
        <span v-if="running" class="count num">{{ running }}</span>
      </UButton>
      <UButton
        v-if="!isGuest()"
        variant="ghost"
        color="neutral"
        square
        icon="i-lucide-message-square-warning"
        :aria-label="$t('report.button')"
        :title="$t('report.button')"
        @click="openReport()"
      />
      <!-- On a paired phone: its pairing screen. On the PC: phone access and settings. -->
      <UButton
        v-if="onDevice()"
        to="/pair"
        variant="ghost"
        color="neutral"
        square
        icon="i-lucide-smartphone"
        :aria-label="$t('phone.thisDevice')"
        :title="$t('phone.thisDevice')"
      />
      <template v-else>
        <UButton
          class="theme-btn"
          variant="ghost"
          color="neutral"
          square
          :icon="app.dark ? 'i-lucide-sun' : 'i-lucide-moon'"
          :aria-label="themeLabel"
          :title="themeLabel"
          @click="toggleTheme"
        />
        <UButton
          variant="ghost"
          color="neutral"
          square
          icon="i-lucide-smartphone"
          :aria-label="$t('phone.button')"
          :title="$t('phone.button')"
          @click="phoneOpen = true"
        />
        <UButton
          to="/analytics"
          variant="ghost"
          color="neutral"
          square
          icon="i-lucide-bar-chart-2"
          :aria-label="$t('analytics.title')"
          :title="$t('analytics.title')"
        />
        <UButton
          to="/settings"
          variant="ghost"
          color="neutral"
          square
          icon="i-lucide-settings"
          :aria-label="$t('settings.title')"
          :title="$t('settings.title')"
        />
      </template>
      </template>
    </div>
    <PhoneAccess v-if="!onDevice() && phoneMounted" v-model:open="phoneOpen" />
    <ReportDialog v-if="reportOpen || reportMounted" />
  </header>
</template>

<style scoped>
.app-header {
  position: sticky; top: 0; z-index: 30;
  background: var(--bg);
  border-bottom: 1px solid var(--rule);
}
.bar-inner {
  display: flex; align-items: center; gap: 10px;
  max-width: 1440px; margin: 0 auto; padding: 0 var(--gutter); height: var(--header-h);
}
.brand { display: inline-flex; align-items: center; gap: 8px; color: var(--ink); text-decoration: none; flex: none; }
.mark { display: grid; place-items: center; width: 26px; height: 26px; border-radius: 7px; background: var(--ink); color: var(--bg); }
.mark .ico { width: 16px; height: 16px; }
.word { font: 650 .95rem/1 var(--sans); }
@media (pointer: coarse) { .brand { min-height: 44px; padding-right: 4px; } }
.crumbs { display: flex; align-items: center; gap: 8px; min-width: 0; flex: 1; font-size: var(--fs-sm); }
.sep { color: var(--faint); }
.crumb { color: var(--ink-2); text-decoration: none; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; display: inline-flex; align-items: center; gap: 6px; min-width: 0; }
.crumb:hover { color: var(--ink); text-decoration: underline; }
.crumb.course { font-weight: 600; color: var(--ink); }
.crumb-text { overflow: hidden; text-overflow: ellipsis; }
.extra { display: flex; align-items: center; }
.extra:empty { display: none; }
.jobs-btn[aria-expanded="true"] { background: var(--surface-2); color: var(--ink); }
.jobs-btn .spin { color: var(--primary); }
.count { background: var(--ink); color: var(--bg); border-radius: 999px; padding: 0 6px; font-size: 11px; line-height: 17px; }
.offline { flex: none; }
.cmd-btn { gap: 6px; color: var(--muted); }
.cmd-btn-kbd {
  padding: 1px 5px;
  border-radius: 4px;
  border: 1px solid var(--rule);
  background: var(--surface-2);
  color: var(--muted);
  font: 500 10.5px/1.3 var(--mono);
}
@media (max-width: 780px) {
  .cmd-btn-label, .cmd-btn-kbd { display: none; }
}
@media (max-width: 560px) {
  .crumb.lib, .crumb.lib + .sep, .crumbs > .sep:first-child { display: none; }
  .jobs-label { display: none; }
  .word { display: none; }
  .bar-inner { gap: 4px; padding-inline: max(8px, var(--gutter)); }
  .crumbs { flex: 1 1 36px; }
  .extra { flex: none; }
}
</style>
