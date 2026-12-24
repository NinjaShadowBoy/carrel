<script setup lang="ts">
import { computed, defineAsyncComponent, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { en as uiEn, fr as uiFr } from '@nuxt/ui/locale'
import AppHeader from '~/components/AppHeader.vue'
import AppSidebar from '~/components/AppSidebar.vue'
import TaskQueueBar from '~/components/TaskQueueBar.vue'
import ConfirmHost from '~/components/ConfirmHost.vue'
import JobsDrawer from '~/components/JobsDrawer.vue'
import ToastHost from '~/components/ToastHost.vue'
// #slice changelog
import WhatsNew from '~/components/WhatsNew.vue'
// #end changelog
import { net } from '~/api/client'
import { libraryGate } from '~/middleware/auth-library.global'
import { useAppStore } from '~/stores/app'
import { useLibraryStore } from '~/stores/library'
import { useUiStore } from '~/stores/ui'
import { registerShortcut } from '@ui-sdk/core/shortcuts'
import { store } from '~/lib/storage'
import { installApp, pwa, wasPairedDevice } from '~/lib/pwa'

// #slice assistant
const AssistantPanel = defineAsyncComponent(() => import('~/components/AssistantPanel.vue'))
// #end assistant
const CommandPalette = defineAsyncComponent(() => import('~/components/CommandPalette.vue'))

const { t, locale } = useI18n()
const uiLocale = computed(() => (locale.value === 'fr' ? uiFr : uiEn))
const route = useRoute()
const appStore = useAppStore()
const libraryStore = useLibraryStore()
const uiStore = useUiStore()
const pairedBefore = wasPairedDevice()
const retrying = ref(false)
// #slice assistant
const assistantMounted = ref(false)
// #end assistant
const commandMounted = ref(false)

// #slice assistant
watch(
  () => uiStore.assistantOpen,
  (isOpen) => {
    if (isOpen) assistantMounted.value = true
  },
  { immediate: true },
)
// #end assistant
watch(
  () => uiStore.commandPaletteOpen,
  (isOpen) => {
    if (isOpen) commandMounted.value = true
  },
  { immediate: true },
)

const showSidebar = computed(
  () =>
    !route.meta.bare &&
    route.name !== 'welcome' &&
    route.name !== 'pair' &&
    !appStore.unpaired &&
    !(pairedBefore && !appStore.info),
)

async function retry() {
  retrying.value = true
  try {
    await appStore.loadApp()
  } finally {
    retrying.value = false
  }
}

watch(
  () => appStore.info?.library?.path,
  (p) => {
    if (p) void libraryStore.loadCourses()
  },
  { immediate: true },
)

// The route guard only runs on navigation. When the first load failed and a
// later one finds no library, onboarding has to open from here.
const router = useRouter()
watch(
  () => (appStore.info ? libraryGate(String(route.name)) : null),
  (gate) => {
    if (gate) void router.replace({ name: gate })
  },
  { immediate: true },
)

const INSTALL_DISMISSED = 'carrel.install_dismissed'
const installDismissed = ref(store.get<boolean>(INSTALL_DISMISSED) === true)
const showInstall = computed(
  () => appStore.onDevice && !pwa.standalone && !installDismissed.value && (!!pwa.prompt || (pwa.ios && pwa.secure)),
)
function dismissInstall() {
  installDismissed.value = true
  store.set(INSTALL_DISMISSED, true)
}

// #slice assistant
let offAssistantShortcut: (() => void) | null = null
// #end assistant
let offCommandShortcut: (() => void) | null = null
onMounted(() => {
  void appStore.loadApp()
  // #slice assistant
  offAssistantShortcut = registerShortcut('mod+j', () => {
    if (!showSidebar.value) return
    uiStore.assistantOpen = !uiStore.assistantOpen
  })
  // #end assistant
  offCommandShortcut = registerShortcut('mod+k', () => {
    uiStore.commandPaletteOpen = !uiStore.commandPaletteOpen
  })
})
onBeforeUnmount(() => {
  // #slice assistant
  offAssistantShortcut?.()
  // #end assistant
  offCommandShortcut?.()
})
</script>

<template>
  <UApp :locale="uiLocale" :toaster="{ position: 'bottom-right', duration: 4500, ui: { viewport: 'w-[min(420px,calc(100vw-24px))] max-w-[min(420px,calc(100vw-24px))] max-sm:inset-x-3 max-sm:w-auto max-sm:max-w-none max-sm:bottom-[max(12px,env(safe-area-inset-bottom))]' } }">
    <a href="#main" class="skip-link">{{ t('app.skip') }}</a>
    <div class="app-shell" :class="{ 'has-sidebar': showSidebar }">
      <AppSidebar v-if="showSidebar" />
      <div class="app-shell-main">
        <AppHeader />
        <TaskQueueBar />
        <div v-if="net.offline || net.browserOffline" class="offline-bar noprint" role="status">
          <UIcon name="i-lucide-wifi-off" class="size-4 flex-none" />
          <span>{{ t('offline.bar') }}</span>
        </div>
        <div v-else-if="appStore.info?.library_status === 'unavailable'" class="offline-bar noprint" role="alert">
          <UIcon name="i-lucide-hard-drive-off" class="size-4 flex-none" />
          <span class="install-text">{{ t('lifecycle.libraryUnavailable') }}</span>
          <UButton to="/library" size="xs" color="warning" variant="solid">
            {{ t('home.switchLibrary') }}
          </UButton>
        </div>
        <div v-if="showInstall" class="install-bar noprint" role="region" :aria-label="t('phone.installTitle')">
          <UIcon name="i-lucide-smartphone" class="size-4 flex-none" />
          <span class="install-text">{{ pwa.prompt ? t('phone.installHint') : t('phone.installIos') }}</span>
          <UButton v-if="pwa.prompt" size="xs" color="primary" variant="solid" @click="installApp">
            {{ t('phone.install') }}
          </UButton>
          <UButton
            size="xs"
            variant="ghost"
            color="neutral"
            square
            icon="i-lucide-x"
            :aria-label="t('common.close')"
            @click="dismissInstall"
          />
        </div>
        <main id="main" tabindex="-1">
          <div v-if="appStore.error && !appStore.info" class="page narrow">
            <UAlert
              v-if="pairedBefore"
              color="warning"
              icon="i-lucide-wifi-off"
              :title="t('phone.unreachableTitle')"
              :description="t('phone.unreachableBody')"
            >
              <template #actions>
                <UButton size="xs" color="primary" variant="solid" :loading="retrying" @click="retry">
                  {{ t('phone.retry') }}
                </UButton>
              </template>
            </UAlert>
            <UAlert v-else color="error" icon="i-lucide-circle-alert" :title="t('app.backendDown')" :description="appStore.error" />
          </div>
          <NuxtPage v-else :transition="false" />
        </main>
      </div>
      <!-- #slice assistant -->
      <AssistantPanel v-if="assistantMounted" />
      <!-- #end assistant -->
    </div>
    <CommandPalette v-if="commandMounted" />
    <JobsDrawer />
    <!-- #slice changelog -->
    <WhatsNew />
    <!-- #end changelog -->
    <ConfirmHost />
    <ToastHost />
  </UApp>
</template>

<style scoped>
.app-shell {
  min-height: 100vh;
  min-height: 100dvh;
  display: flex;
}
.app-shell-main {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
}
.offline-bar,
.install-bar {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 8px var(--gutter);
  border-bottom: 1px solid var(--rule);
  font-size: var(--fs-sm);
}
.offline-bar { background: var(--warn-soft); color: var(--warn); }
.install-bar { background: var(--surface-2); color: var(--ink-2); }
.install-text { flex: 1; min-width: 0; }
</style>
