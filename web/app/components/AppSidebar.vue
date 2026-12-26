<script setup lang="ts">
// Collapsible desktop navigation sidebar with a compact static Carrel Assistant card.
// Auto-hidden on mobile and on focus routes (lesson / attempt).
import ButlerSpot from '~/components/ButlerSpot.vue'
import { computed, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRoute, useRouter } from 'vue-router'
import { store } from '~/lib/storage'
import Icon from './Icon.vue'
import { useAppStore } from '~/stores/app'
import { useDataCacheStore } from '~/stores/cache'
import { useLibraryStore } from '~/stores/library'
import { useUiStore } from '~/stores/ui'
import { api } from '~/api/client'
import { fmtNumber } from '~/lib/format'
import { reportError } from '~/stores/toasts'
import { useQuitApp } from '~/composables/useQuitApp'

const { t } = useI18n()
const route = useRoute()
const router = useRouter()
const appStore = useAppStore()
const cache = useDataCacheStore()
const libStore = useLibraryStore()

// #slice analytics
function prefetchAnalytics() {
  void cache.swr('analytics:settings-usage', () => api.usage(), { ttlMs: 60_000 }).catch(() => {})
}
// #end analytics
const uiStore = useUiStore()
const { quitting, quitApp } = useQuitApp()

const isMac = typeof navigator !== 'undefined' && /mac|iphone|ipad|ipod/i.test(navigator.platform || navigator.userAgent)
// #slice assistant
const assistantKbd = isMac ? '⌘J' : 'Ctrl J'
// #end assistant
const collapsed = ref(store.get<boolean>('carrel.sidebar.collapsed') === true)
watch(collapsed, value => store.set('carrel.sidebar.collapsed', value))

const courseCount = computed(() => libStore.cards.length)
const totalDue = computed(() => libStore.cards.reduce((s, c) => s + (c.stats?.due ?? 0), 0))

const isCoursesActive = computed(() => route.name === 'home' && uiStore.dashboardFilter !== 'due')
const isDueActive = computed(() => route.name === 'home' && uiStore.dashboardFilter === 'due')

function goCourses() {
  uiStore.dashboardFilter = 'all'
  if (route.name !== 'home') void router.push({ name: 'home' })
}

function goDue() {
  uiStore.dashboardFilter = 'due'
  uiStore.dashboardSort = 'due'
  if (route.name !== 'home') void router.push({ name: 'home' })
}

// #slice assistant
function openAssistant() {
  uiStore.openAssistant('')
}
// #end assistant

async function toggleTheme() {
  try {
    await appStore.saveSettings({ theme: appStore.dark ? 'light' : 'dark' })
  } catch (e) {
    reportError(e, t('settings.saveFailed'))
  }
}
</script>

<template>
  <aside class="app-sidebar noprint" :class="{ collapsed }" :aria-label="t('sidebar.navLabel')">
    <div class="sb-top">
      <RouterLink to="/" class="sb-brand" :aria-label="t('app.home')">
        <span class="sb-mark" aria-hidden="true"><Icon name="logo" /></span>
        <span v-if="!collapsed" class="sb-word">Carrel</span>
      </RouterLink>
      <UButton
        variant="ghost"
        color="neutral"
        size="xs"
        square
        :icon="collapsed ? 'i-lucide-panel-left-open' : 'i-lucide-panel-left-close'"
        :aria-label="collapsed ? t('sidebar.expand') : t('sidebar.collapse')"
        :title="collapsed ? t('sidebar.expand') : t('sidebar.collapse')"
        @click="collapsed = !collapsed"
      />
    </div>

    <RouterLink
      v-if="!appStore.onDevice && appStore.info?.library"
      to="/library"
      class="sb-lib"
      :aria-label="appStore.info.library.name"
      :title="appStore.info.library.path"
    >
      <UIcon name="i-lucide-folder-sync" class="size-4 shrink-0 text-muted" aria-hidden="true" />
      <template v-if="!collapsed">
        <span class="sb-lib-name">{{ appStore.info.library.name }}</span>
        <UIcon name="i-lucide-chevrons-up-down" class="size-3.5 shrink-0 text-muted" aria-hidden="true" />
      </template>
    </RouterLink>

    <nav class="sb-nav">
      <button
        type="button"
        class="sb-item"
        :class="{ active: isCoursesActive || !!route.params.id }"
        :aria-current="isCoursesActive ? 'page' : undefined"
        :title="collapsed ? t('sidebar.courses') : undefined"
        @click="goCourses"
      >
        <UIcon name="i-lucide-library" class="size-4 shrink-0" aria-hidden="true" />
        <span v-if="!collapsed" class="sb-item-label">{{ t('sidebar.courses') }}</span>
        <span v-if="!collapsed && courseCount" class="sb-badge num">{{ fmtNumber(courseCount) }}</span>
      </button>

      <button
        type="button"
        class="sb-item"
        :class="{ active: isDueActive }"
        :aria-current="isDueActive ? 'page' : undefined"
        :title="collapsed ? t('sidebar.dueReviews') : undefined"
        @click="goDue"
      >
        <UIcon name="i-lucide-zap" class="size-4 shrink-0" aria-hidden="true" />
        <span v-if="!collapsed" class="sb-item-label">{{ t('sidebar.dueReviews') }}</span>
        <span v-if="!collapsed && totalDue > 0" class="sb-badge hot num">{{ fmtNumber(totalDue) }}</span>
      </button>

      <!-- #slice analytics -->
      <RouterLink
        v-if="!appStore.onDevice"
        to="/analytics"
        class="sb-item"
        :class="{ active: route.name === 'analytics' }"
        :title="collapsed ? t('sidebar.analytics') : undefined"
        @pointerdown="prefetchAnalytics"
        @mouseenter="prefetchAnalytics"
        @focusin="prefetchAnalytics"
      >
        <UIcon name="i-lucide-bar-chart-2" class="size-4 shrink-0" aria-hidden="true" />
        <span v-if="!collapsed" class="sb-item-label">{{ t('sidebar.analytics') }}</span>
      </RouterLink>
      <!-- #end analytics -->

      <RouterLink
        v-if="!appStore.onDevice"
        to="/settings"
        class="sb-item"
        :class="{ active: route.name === 'settings' }"
        :title="collapsed ? t('sidebar.settings') : undefined"
      >
        <UIcon name="i-lucide-settings" class="size-4 shrink-0" aria-hidden="true" />
        <span v-if="!collapsed" class="sb-item-label">{{ t('sidebar.settings') }}</span>
      </RouterLink>
    </nav>

    <div class="sb-bottom">
      <!-- #slice assistant -->
      <button
        type="button"
        class="sb-item sb-assistant-row"
        :aria-expanded="uiStore.assistantOpen"
        :title="collapsed ? `${t('assistant.title')} (${assistantKbd})` : undefined"
        @click="openAssistant"
      >
        <ButlerSpot bust :size="28" class="sb-butler"><UIcon name="i-lucide-sparkles" class="size-4 shrink-0" aria-hidden="true" /></ButlerSpot>
        <template v-if="!collapsed">
          <span class="sb-item-label">{{ t('sidebar.assistantTitle') }}</span>
          <kbd class="sb-kbd">{{ assistantKbd }}</kbd>
        </template>
      </button>
      <!-- #end assistant -->

      <div class="sb-foot">
        <UBadge
          v-if="appStore.onDevice && appStore.info?.device"
          color="neutral"
          variant="soft"
          size="xs"
          class="sb-scope"
        >
          {{ collapsed ? appStore.info.device.scope[0]?.toUpperCase() : t(`sidebar.scope.${appStore.info.device.scope}`) }}
        </UBadge>
        <UButton
          v-if="!appStore.onDevice"
          variant="ghost"
          color="neutral"
          size="xs"
          square
          :icon="appStore.dark ? 'i-lucide-sun' : 'i-lucide-moon'"
          :aria-label="appStore.dark ? t('settings.themes.toLight') : t('settings.themes.toDark')"
          :title="appStore.dark ? t('settings.themes.toLight') : t('settings.themes.toDark')"
          @click="toggleTheme"
        />
        <UButton
          v-if="appStore.info && !appStore.onDevice"
          class="sb-quit"
          variant="ghost"
          color="neutral"
          size="xs"
          square
          icon="i-lucide-power"
          :loading="quitting"
          :aria-label="t('settings.quit')"
          :title="t('settings.quit')"
          @click="quitApp"
        />
      </div>
    </div>
  </aside>
</template>

<style scoped>
.app-sidebar {
  display: none;
}

@media (min-width: 960px) {
  .app-sidebar {
    position: sticky;
    top: 0;
    height: 100vh;
    height: 100dvh;
    width: 220px;
    flex: 0 0 220px;
    display: flex;
    flex-direction: column;
    gap: 16px;
    padding: 10px 12px 12px;
    overflow-y: auto;
    scrollbar-width: thin;
    background: var(--surface);
    border-right: 1px solid var(--rule);
    transition: width var(--t) var(--ease), flex-basis var(--t) var(--ease);
    z-index: 25;
  }
  .app-sidebar.collapsed {
    width: 64px;
    flex-basis: 64px;
    padding-inline: 10px;
  }
}

.sb-top {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
  min-height: 36px;
}
.app-sidebar.collapsed .sb-top {
  flex-direction: column;
  gap: 8px;
}
.sb-brand {
  display: inline-flex;
  align-items: center;
  gap: 9px;
  color: var(--ink);
  text-decoration: none;
  padding: 2px 6px;
}
.sb-brand:hover .sb-mark { transform: scale(1.04); }
.sb-mark {
  display: grid;
  place-items: center;
  width: 26px;
  height: 26px;
  border-radius: 7px;
  background: var(--ink);
  color: var(--bg);
  box-shadow: inset 0 1px 0 rgb(255 255 255 / 12%), 0 1px 2px rgb(9 9 11 / 12%);
  transition: transform var(--t-fast) var(--ease);
}
.sb-mark .ico { width: 26px; height: 26px; }
.sb-word { font: 700 1.15rem/1 var(--sans); letter-spacing: -0.025em; }

.sb-lib {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 9px;
  border-radius: 9px;
  border: 1px solid var(--rule);
  background: var(--bg);
  color: var(--ink);
  text-decoration: none;
  transition: border-color var(--t-fast), background-color var(--t-fast);
}
.sb-lib:hover { border-color: var(--rule); background: var(--surface-2); text-decoration: none; }
.app-sidebar.collapsed .sb-lib { justify-content: center; padding: 8px; }
.sb-lib-name { flex: 1; min-width: 0; font-size: var(--fs-sm); font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

.sb-nav {
  display: flex;
  flex-direction: column;
  gap: 4px;
  flex: 1;
}
.sb-item {
  display: flex;
  align-items: center;
  gap: 12px;
  width: 100%;
  min-height: 40px;
  padding: 9px 10px;
  border: 0;
  border-radius: 8px;
  background: transparent;
  color: var(--ink-2);
  font: 500 var(--fs-ui)/1.3 var(--sans);
  text-decoration: none;
  text-align: left;
  cursor: pointer;
  transition: background-color var(--t-fast), color var(--t-fast);
}
.app-sidebar.collapsed .sb-item { justify-content: center; padding: 9px; }
.sb-item:hover { background: var(--surface-2); color: var(--ink); text-decoration: none; }
.sb-item.active, .sb-assistant-row[aria-expanded="true"] { background: var(--primary-soft); color: var(--ink); font-weight: 600; }
.sb-item.active > :first-child, .sb-assistant-row[aria-expanded="true"] > :first-child { color: var(--primary); }
.sb-item > :first-child { width: 18px; height: 18px; }
/* Wider than an icon, without moving the label or growing the row. */
.sb-item > .sb-butler { width: 28px; height: 28px; margin: -5px; }
.sb-item:active { background: var(--surface-3); }
.sb-item-label { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.sb-badge {
  padding: 0 6px;
  border-radius: 999px;
  background: transparent;
  color: var(--muted);
  font-size: 11.5px;
  line-height: 18px;
  font-weight: 500;
}
.sb-badge.hot {
  background: var(--primary-soft);
  color: var(--primary);
  font-weight: 600;
}

.sb-bottom {
  display: grid;
  gap: 6px;
  margin-top: auto;
}
.sb-assistant-row {
  color: var(--ink-2);
}
.sb-kbd {
  font: 500 10.5px/1.2 var(--sans);
  color: var(--muted);
  padding: 1px 5px;
  border-radius: 4px;
  border: 1px solid var(--rule);
  background: var(--surface);
  flex: none;
}
.sb-foot {
  display: flex;
  align-items: center;
  justify-content: flex-end;
  gap: 8px;
  padding-top: 8px;
  border-top: 1px solid var(--rule);
}
.app-sidebar.collapsed .sb-foot { flex-direction: column; justify-content: center; gap: 4px; }
.sb-scope { margin-right: auto; }
.sb-quit:hover,
.sb-quit:focus-visible {
  color: var(--bad);
  background: var(--bad-soft);
}
@media (prefers-reduced-motion: reduce) {
  .app-sidebar { transition: none; }
}
</style>
