<script setup lang="ts">
import { computed, defineAsyncComponent, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRoute, useRouter } from 'vue-router'
import Icon from './Icon.vue'
import { app, onDevice, saveSettings } from '../stores/app'
import { reportError } from '../stores/toasts'
import { net } from '../api/client'
import { wasPairedDevice } from '../lib/pwa'

const pairedBefore = wasPairedDevice()
const isMac = typeof navigator !== 'undefined' && /mac|iphone|ipad|ipod/i.test(navigator.platform || navigator.userAgent)
const kbdLabel = isMac ? '⌘K' : 'Ctrl K'
const scrolled = ref(false)
function onScroll() {
  scrolled.value = window.scrollY > 4
}
onMounted(() => {
  onScroll()
  window.addEventListener('scroll', onScroll, { passive: true })
})
onBeforeUnmount(() => window.removeEventListener('scroll', onScroll))

// Loaded on first open: it carries the QR encoder.
const PhoneAccess = defineAsyncComponent(() => import('./PhoneAccess.vue'))
const ReportDialog = defineAsyncComponent(() => import('./ReportDialog.vue'))
// #slice rewards
const SoundMenu = defineAsyncComponent(() => import('./rewards/SoundMenu.vue'))
// #end rewards
const phoneOpen = ref(false)
const phoneMounted = ref(false)
watch(phoneOpen, (o) => o && (phoneMounted.value = true))
const reportMounted = ref(false)
watch(reportOpen, (o) => o && (reportMounted.value = true))
import { activeJobs, drawerOpen, sse } from '../stores/jobs'
import { library } from '../stores/library'
import { openReport, reportOpen } from '../stores/report'
import { useUiStore } from '../stores/ui'
import { useQuitApp } from '../composables/useQuitApp'

const { t } = useI18n()
const route = useRoute()
const router = useRouter()
const uiStore = useUiStore()
const { quitting, quitApp } = useQuitApp()
const menuOpen = ref(false)
const courseId = computed(() => (typeof route.params.id === 'string' ? route.params.id : null))
const course = computed(() => library.cards.find((c) => c.id === courseId.value))
const totalDue = computed(() => library.cards.reduce((s, c) => s + (c.stats?.due ?? 0), 0))
const running = computed(() => activeJobs.value.length)
interface MobItem { k: string; i: string; l: string; a?: boolean; b?: number; fn: () => unknown }
const mobItems = computed<MobItem[]>(() => {
  const r = route.name
  const due = r === 'home' && uiStore.dashboardFilter === 'due'
  const dev = onDevice()
  return [
    { k: 'c', i: 'i-lucide-library', l: t('sidebar.courses'), a: r === 'home' && !due, fn: () => { uiStore.dashboardFilter = 'all'; if (r !== 'home') void router.push({ name: 'home' }) } },
    { k: 'd', i: 'i-lucide-zap', l: t('sidebar.dueReviews'), a: due, b: totalDue.value, fn: () => { uiStore.dashboardFilter = 'due'; uiStore.dashboardSort = 'due'; if (r !== 'home') void router.push({ name: 'home' }) } },
    ...(dev
      ? [{ k: 'p', i: 'i-lucide-smartphone', l: t('phone.thisDevice'), a: r === 'pair', fn: () => router.push('/pair') }]
      : [
          // #slice analytics
          { k: 'a', i: 'i-lucide-bar-chart-2', l: t('sidebar.analytics'), a: r === 'analytics', fn: () => router.push('/analytics') },
          // #end analytics
          { k: 'l', i: 'i-lucide-folder-sync', l: t('home.library'), a: r === 'library', fn: () => router.push('/library') },
          { k: 'p', i: 'i-lucide-smartphone', l: t('phone.button'), fn: () => { phoneOpen.value = true } },
        ]),
    { k: 'r', i: 'i-lucide-message-square-warning', l: t('report.button'), fn: openReport },
    ...(dev ? [] : [{ k: 's', i: 'i-lucide-settings', l: t('sidebar.settings'), a: r === 'settings', fn: () => router.push('/settings') }]),
  ]
})
function runMob(fn: () => unknown) {
  menuOpen.value = false
  void fn()
}
const pageCrumb = computed(() => {
  if (route.name === 'settings') return t('settings.title')
  // #slice analytics
  if (route.name === 'analytics') return t('analytics.title')
  // #end analytics
  if (route.name === 'new') return t('home.newCourse')
  if (route.name === 'library') return t('home.library')
  return ''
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
  <header class="app-header noprint" :class="{ scrolled }">
    <div class="bar-inner" :class="{ 'at-home': route.name === 'home' }">
      <RouterLink to="/" class="brand desk-hide-dup" :aria-label="$t('app.home')">
        <span class="mark" aria-hidden="true"><Icon name="logo" /></span>
        <span class="word">Carrel</span>
      </RouterLink>

      <nav class="crumbs" :aria-label="$t('app.breadcrumb')">
        <template v-if="app.info?.library">
          <span class="sep desk-hide-dup" aria-hidden="true">/</span>
          <RouterLink to="/" class="crumb lib">{{ app.info.library.name }}</RouterLink>
        </template>
        <template v-if="courseId">
          <span class="sep" aria-hidden="true">/</span>
          <RouterLink :to="{ name: 'learn', params: { id: courseId } }" class="crumb course">
            <span class="dot" aria-hidden="true"></span>
            <span class="crumb-text">{{ course?.short || course?.title || courseId }}</span>
          </RouterLink>
        </template>
        <template v-else-if="pageCrumb">
          <span class="sep" aria-hidden="true">/</span>
          <span class="crumb course">{{ pageCrumb }}</span>
        </template>
      </nav>

      <div id="header-extra" class="extra"></div>

      <UBadge v-if="net.offline || net.browserOffline" color="warning" class="offline" role="status">{{ $t('offline.badge') }}</UBadge>
      <UBadge v-else-if="!app.unpaired && sse.reconnecting" color="warning" variant="soft" class="offline" role="status">
        {{ $t('lifecycle.reconnecting') }}
      </UBadge>
      <UBadge v-else-if="!app.unpaired && sse.everConnected && !sse.connected" color="warning" class="offline" role="status">
        {{ $t('app.offline') }}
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
        <kbd class="cmd-btn-kbd">{{ kbdLabel }}</kbd>
      </UButton>
      <!-- #slice rewards -->
      <SoundMenu v-if="app.info?.library" />
      <!-- #end rewards -->
      <!-- #slice assistant -->
      <UButton
        v-if="!uiStore.activeExamInProgress"
        class="asst-trigger-btn desk-hide-dup"
        variant="ghost"
        color="neutral"
        square
        icon="i-lucide-sparkles"
        :aria-expanded="uiStore.assistantOpen"
        :aria-label="$t('assistant.title')"
        :title="$t('assistant.title')"
        @click="uiStore.assistantOpen = !uiStore.assistantOpen"
      />
      <!-- #end assistant -->
      <UButton
        class="jobs-btn"
        :class="{ 'is-running': running > 0 }"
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
      <span class="header-sep" aria-hidden="true"></span>
      <div class="util-group">
        <UButton
          class="hide-xs"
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
            class="theme-btn desk-hide-dup"
            variant="ghost"
            color="neutral"
            square
            :icon="app.dark ? 'i-lucide-sun' : 'i-lucide-moon'"
            :aria-label="themeLabel"
            :title="themeLabel"
            @click="toggleTheme"
          />
          <UButton
            class="hide-xs"
            variant="ghost"
            color="neutral"
            square
            icon="i-lucide-smartphone"
            :aria-label="$t('phone.button')"
            :title="$t('phone.button')"
            @click="phoneOpen = true"
          />
          <!-- #slice analytics -->
          <UButton
            to="/analytics"
            variant="ghost"
            color="neutral"
            square
            class="nav-icon desk-hide-dup hide-sm"
            :class="{ 'is-active': route.name === 'analytics' }"
            icon="i-lucide-bar-chart-2"
            :aria-label="$t('analytics.title')"
            :title="$t('analytics.title')"
          />
          <!-- #end analytics -->
          <UButton
            to="/settings"
            variant="ghost"
            color="neutral"
            square
            class="nav-icon desk-hide-dup hide-xs"
            :class="{ 'is-active': route.name === 'settings' }"
            icon="i-lucide-settings"
            :aria-label="$t('settings.title')"
            :title="$t('settings.title')"
          />
        </template>
      </div>
      <UPopover v-model:open="menuOpen" :content="{ side: 'bottom', align: 'end', sideOffset: 6 }">
        <UButton
          class="desk-hide-dup mobile-menu-btn" :class="{ 'focus-menu': route.meta.bare }"
          variant="ghost"
          color="neutral"
          square
          icon="i-lucide-menu"
          :aria-label="$t('sidebar.navLabel')"
          :title="$t('sidebar.navLabel')"
        />
        <template #content>
          <nav class="mob-nav" :aria-label="$t('sidebar.navLabel')">
            <button v-for="m in mobItems" :key="m.k" type="button" class="mob-item" :class="{ active: m.a }" @click="runMob(m.fn)">
              <UIcon :name="m.i" class="size-4 shrink-0" aria-hidden="true" />
              <span class="mob-label">{{ m.l }}</span>
              <span v-if="m.b" class="mob-badge num">{{ m.b }}</span>
            </button>
            <template v-if="app.info && !onDevice()">
              <div class="mob-sep" aria-hidden="true"></div>
              <button type="button" class="mob-item mob-quit" :disabled="quitting" @click="runMob(quitApp)">
                <UIcon name="i-lucide-power" class="size-4 shrink-0" aria-hidden="true" />
                <span class="mob-label">{{ $t('settings.quit') }}</span>
              </button>
            </template>
          </nav>
        </template>
      </UPopover>
      </template>
    </div>
    <PhoneAccess v-if="!onDevice() && phoneMounted" v-model:open="phoneOpen" />
    <ReportDialog v-if="reportOpen || reportMounted" />
  </header>
</template>

<style scoped>
.app-header {
  position: sticky; top: 0; z-index: 30;
  background: var(--surface);
  border-bottom: 1px solid var(--rule);
  transition: box-shadow var(--t), border-color var(--t);
}
.app-header.scrolled {
  box-shadow: var(--shadow-s);
  border-bottom-color: var(--rule-strong);
}
.bar-inner {
  display: flex; align-items: center; gap: 8px; min-width: 0;
  max-width: 1440px; margin: 0 auto; padding: 0 var(--gutter); height: var(--header-h);
}
.brand {
  display: inline-flex; align-items: center; gap: 8px; color: var(--ink); text-decoration: none; flex: none;
  padding: 4px 6px 4px 2px; margin-left: -2px; border-radius: 8px;
  transition: opacity var(--t-fast) var(--ease);
}
.brand:hover { text-decoration: none; }
.brand:hover .mark { transform: scale(1.04); }
.mark {
  display: grid; place-items: center; width: 26px; height: 26px; border-radius: 7px;
  background: var(--ink); color: var(--bg);
  box-shadow: inset 0 1px 0 rgb(255 255 255 / 12%), 0 1px 2px rgb(9 9 11 / 12%);
  transition: transform var(--t-fast) var(--ease);
}
.mark .ico { width: 26px; height: 26px; }
.word { font: 700 1.0625rem/1 var(--sans); letter-spacing: -0.025em; }
@media (pointer: coarse) { .brand { min-height: 44px; padding-right: 4px; } }
.crumbs { display: flex; align-items: center; gap: 6px; min-width: 0; flex: 1; font-size: var(--fs-sm); }
.sep { color: var(--faint); font-weight: 400; }
.crumb {
  color: var(--ink-2); text-decoration: none; white-space: nowrap; overflow: hidden; text-overflow: ellipsis;
  display: inline-flex; align-items: center; gap: 6px; min-width: 0;
  padding: 3px 7px; margin: 0 -4px; border-radius: 6px;
  transition: background-color var(--t-fast), color var(--t-fast);
}
.crumb:hover { color: var(--ink); background: var(--surface-2); text-decoration: none; }
.crumb.course { font-weight: 600; color: var(--ink); }
.crumb-text { overflow: hidden; text-overflow: ellipsis; }
.extra { display: flex; align-items: center; }
.extra:empty { display: none; }
.header-sep { width: 1px; height: 18px; background: var(--rule); flex: none; margin: 0 2px; }
.util-group { display: inline-flex; align-items: center; gap: 2px; flex: none; }
.nav-icon.is-active { background: var(--surface-2); color: var(--ink); }
@media (min-width: 960px) {
  .desk-hide-dup { display: none; }
  .mobile-menu-btn.focus-menu { display: inline-flex; }
  .at-home .crumbs { display: none; }
  .at-home .cmd-btn { margin-right: auto; }
  .cmd-btn { width: clamp(190px, 20vw, 286px); min-height: 34px; font-size: var(--fs-sm); }
  .cmd-btn-kbd { margin-left: auto; }
  .util-group > button { min-width: 32px; min-height: 32px; justify-content: center; }
}
.jobs-btn[aria-expanded="true"] { background: var(--surface-2); color: var(--ink); }
.jobs-btn.is-running { background: var(--primary-soft); color: var(--primary); }
.jobs-btn .spin { color: var(--primary); }
.count { background: var(--primary); color: var(--primary-ink); border-radius: 999px; padding: 0 7px; font-size: var(--fs-sm); line-height: 19px; font-weight: 600; }
.offline { flex: none; }
.cmd-btn { gap: 8px; color: var(--muted); padding-inline: 10px 7px; background: var(--bg); }
.cmd-btn:hover { color: var(--ink); }
.cmd-btn-kbd {
  padding: 1px 6px;
  border-radius: 4px;
  border: 1px solid var(--rule);
  background: var(--surface-2);
  color: var(--muted);
  font: 500 var(--fs-xs)/1.3 var(--sans);
}
@media (max-width: 959px) {
  .bar-inner { gap: 4px; padding-inline: 10px; }
  .bar-inner > button, .util-group > :is(button, a) {
    flex: none; min-width: 36px; min-height: 38px; padding-inline: 6px;
    align-items: center; justify-content: center;
  }
}
@media (max-width: 820px) {
  .cmd-btn-label, .cmd-btn-kbd { display: none; }
  .bar-inner > .cmd-btn { gap: 0; }
  .header-sep { display: none; }
}
@media (max-width: 560px) {
  .crumb.lib, .crumb.lib + .sep, .crumbs > .sep:first-child { display: none; }
  .cmd-btn { justify-content: center; padding-inline: 6px; }
  .jobs-label { display: none; }
  .bar-inner > .jobs-btn:not(.is-running) { gap: 0; }
  .word { display: none; }
  .bar-inner { gap: 2px; padding-inline: 8px; }
  .crumbs { flex: 1 1 24px; overflow: hidden; }
  .extra { flex: none; }
  .bar-inner:has(.extra:not(:empty)) .theme-btn { display: none; }
  .hide-sm { display: none; }
}
@media (max-width: 440px) {
  .hide-xs { display: none; }
  .crumbs { display: flex; flex: 1 1 0; min-width: 0; overflow: hidden; }
  .crumb.course { max-width: 100%; }
  .crumb-text { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
}
.mob-nav {
  max-height: calc(100dvh - var(--header-h) - 24px);
  overflow-y: auto;
  min-width: 210px;
  max-width: calc(100vw - 24px);
  padding: 5px;
  display: grid;
  gap: 2px;
  background: var(--surface);
  color: var(--ink);
  border-radius: 10px;
}
.mob-item {
  display: flex;
  align-items: center;
  gap: 10px;
  width: 100%;
  min-height: 36px;
  padding: 6px 10px;
  border: 0;
  border-radius: 7px;
  background: transparent;
  color: var(--ink-2);
  font: 500 var(--fs-sm)/1.3 var(--sans);
  text-align: left;
  cursor: pointer;
}
.mob-item:hover, .mob-item.active { background: var(--surface-2); color: var(--ink); }
.mob-item.active { font-weight: 600; }
.mob-label { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.mob-badge {
  padding: 0 6px;
  border-radius: 999px;
  background: var(--surface-3);
  color: var(--ink);
  font-size: 11px;
  font-weight: 600;
  line-height: 18px;
}
.mob-sep { height: 1px; background: var(--rule); margin: 3px 4px; }
.mob-quit:hover, .mob-quit:focus-visible { background: var(--bad-soft); color: var(--bad); }
.mob-quit:disabled { opacity: 0.6; cursor: not-allowed; }
@media (pointer: coarse) {
  .mob-item { min-height: 44px; }
}
.asst-trigger-btn[aria-expanded="true"] { background: var(--primary-soft); color: var(--primary); }
</style>
