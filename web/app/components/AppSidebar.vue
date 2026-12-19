<script setup lang="ts">
// Collapsible desktop navigation sidebar with a compact static Carrel Assistant card.
// Auto-hidden on mobile and on focus routes (lesson / attempt).
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRoute, useRouter } from 'vue-router'
import Icon from './Icon.vue'
import { useAppStore } from '~/stores/app'
import { useJobsStore } from '~/stores/jobs'
import { useLibraryStore } from '~/stores/library'
import { useUiStore } from '~/stores/ui'
import { buildProactiveChips } from '~/lib/proactiveContext'
import { fmtNumber } from '~/lib/format'
import { reportError } from '~/stores/toasts'

const { t } = useI18n()
const route = useRoute()
const router = useRouter()
const appStore = useAppStore()
const libStore = useLibraryStore()
const jobsStore = useJobsStore()
const uiStore = useUiStore()

const collapsed = ref(false)

const activeCourseId = computed(() => (typeof route.params.id === 'string' ? route.params.id : null))
const courseCount = computed(() => libStore.cards.length)
const totalDue = computed(() => libStore.cards.reduce((s, c) => s + (c.stats?.due ?? 0), 0))

const topChip = computed(() =>
  buildProactiveChips(
    {
      courses: libStore.cards,
      jobs: jobsStore.jobList,
      activeCourseId: activeCourseId.value,
      lang: appStore.info?.settings.ui_lang ?? 'en',
    },
    1,
  )[0] ?? null,
)

const nudgeText = computed(() => {
  if (topChip.value) return topChip.value.label
  return t('sidebar.assistantIdle')
})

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

function openAssistant() {
  uiStore.openAssistant('')
}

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
      :title="appStore.info.library.path"
    >
      <UIcon name="i-lucide-folder-sync" class="size-4 shrink-0 text-muted" aria-hidden="true" />
      <template v-if="!collapsed">
        <span class="sb-lib-name">{{ appStore.info.library.name }}</span>
        <span class="sb-lib-hint">{{ t('sidebar.switch') }}</span>
      </template>
    </RouterLink>

    <nav class="sb-nav">
      <button
        type="button"
        class="sb-item"
        :class="{ active: isCoursesActive }"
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
        :title="collapsed ? t('sidebar.dueReviews') : undefined"
        @click="goDue"
      >
        <UIcon name="i-lucide-zap" class="size-4 shrink-0" aria-hidden="true" />
        <span v-if="!collapsed" class="sb-item-label">{{ t('sidebar.dueReviews') }}</span>
        <span v-if="!collapsed && totalDue > 0" class="sb-badge hot num">{{ fmtNumber(totalDue) }}</span>
      </button>

      <RouterLink
        v-if="!appStore.onDevice"
        to="/analytics"
        class="sb-item"
        :class="{ active: route.name === 'analytics' }"
        :title="collapsed ? t('sidebar.analytics') : undefined"
      >
        <UIcon name="i-lucide-bar-chart-2" class="size-4 shrink-0" aria-hidden="true" />
        <span v-if="!collapsed" class="sb-item-label">{{ t('sidebar.analytics') }}</span>
      </RouterLink>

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
      <button
        type="button"
        class="sb-assistant"
        :class="{ 'is-compact': collapsed }"
        :title="collapsed ? t('assistant.title') : undefined"
        @click="openAssistant"
      >
        <span class="sb-asst-icon" aria-hidden="true">
          <UIcon name="i-lucide-sparkles" class="size-4" />
        </span>
        <span v-if="!collapsed" class="sb-asst-text">
          <span class="sb-asst-title">{{ t('sidebar.assistantTitle') }}</span>
          <span class="sb-asst-nudge">{{ nudgeText }}</span>
        </span>
      </button>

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
    width: 244px;
    flex: 0 0 244px;
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 12px 12px 14px;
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
  padding: 2px;
}
.sb-mark {
  display: grid;
  place-items: center;
  width: 26px;
  height: 26px;
  border-radius: 7px;
  background: var(--ink);
  color: var(--bg);
}
.sb-mark .ico { width: 15px; height: 15px; }
.sb-word { font: 700 1.05rem/1 var(--sans); letter-spacing: -0.025em; }

.sb-lib {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 8px 10px;
  border-radius: 9px;
  border: 1px solid var(--rule);
  background: var(--surface-2);
  color: var(--ink);
  text-decoration: none;
  transition: border-color var(--t-fast), background-color var(--t-fast);
}
.sb-lib:hover { border-color: var(--rule-strong); background: var(--surface-3); text-decoration: none; }
.app-sidebar.collapsed .sb-lib { justify-content: center; padding: 8px; }
.sb-lib-name { flex: 1; min-width: 0; font-size: var(--fs-sm); font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.sb-lib-hint { font-size: 11px; color: var(--muted); flex: none; }

.sb-nav {
  display: flex;
  flex-direction: column;
  gap: 3px;
  flex: 1;
}
.sb-item {
  display: flex;
  align-items: center;
  gap: 10px;
  width: 100%;
  padding: 8px 10px;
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
.sb-item.active { background: var(--primary-soft); color: var(--primary); font-weight: 600; }
.sb-item-label { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.sb-badge {
  padding: 0 7px;
  border-radius: 999px;
  background: var(--surface-3);
  color: var(--ink-2);
  font-size: 11.5px;
  line-height: 19px;
  font-weight: 600;
}
.sb-badge.hot {
  background: var(--primary);
  color: var(--primary-ink);
}

.sb-bottom {
  display: grid;
  gap: 10px;
  margin-top: auto;
}
.sb-assistant {
  display: flex;
  align-items: center;
  gap: 10px;
  width: 100%;
  padding: 10px;
  border-radius: 10px;
  border: 1px solid var(--primary-line);
  background: var(--primary-soft);
  color: var(--ink);
  text-align: left;
  cursor: pointer;
  transition: border-color var(--t-fast), transform var(--t-fast);
}
.sb-assistant:hover { border-color: var(--primary); transform: translateY(-1px); }
.sb-assistant.is-compact { justify-content: center; padding: 9px; }
.sb-asst-icon {
  display: grid;
  place-items: center;
  width: 28px;
  height: 28px;
  border-radius: 8px;
  background: var(--surface);
  color: var(--primary);
  flex: none;
  border: 1px solid var(--rule);
}
.sb-asst-text { display: flex; flex-direction: column; min-width: 0; }
.sb-asst-title { font: 600 var(--fs-sm)/1.2 var(--sans); color: var(--ink); }
.sb-asst-nudge { font-size: 11.5px; line-height: 1.3; color: var(--muted); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

.sb-foot {
  display: flex;
  align-items: center;
  justify-content: flex-end;
  gap: 8px;
  padding-top: 8px;
  border-top: 1px solid var(--rule);
}
.app-sidebar.collapsed .sb-foot { justify-content: center; }
.sb-scope { margin-right: auto; }
@media (prefers-reduced-motion: reduce) {
  .app-sidebar, .sb-assistant { transition: none; }
  .sb-assistant:hover { transform: none; }
}
</style>
