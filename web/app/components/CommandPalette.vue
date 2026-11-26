<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import {
  Command,
  CommandEmpty,
  CommandGroup,
  CommandGroupLabel,
  CommandInput,
  CommandItem,
  CommandList,
  CommandSeparator,
} from '@ui-sdk/vue/command'
import {
  Dialog,
  DialogBackdrop,
  DialogContent,
  DialogTitle,
} from '@ui-sdk/vue/dialog'
import { registerShortcut } from '@ui-sdk/core/shortcuts'
import { onBeforeUnmount, onMounted } from 'vue'
import { useAppStore } from '~/stores/app'
import { useJobsStore } from '~/stores/jobs'
import { useLibraryStore } from '~/stores/library'
import { useUiStore } from '~/stores/ui'

const { t } = useI18n()
const route = useRoute()
const router = useRouter()
const appStore = useAppStore()
const libStore = useLibraryStore()
const jobsStore = useJobsStore()
const uiStore = useUiStore()

const activeCourseId = computed(() => (typeof route.params.id === 'string' ? route.params.id : null))
const activeCourse = computed(() => libStore.cards.find((c) => c.id === activeCourseId.value))
const courseTabs = computed(() => {
  if (!activeCourseId.value) return []
  const base = [
    { value: 'tab:learn', label: t('tabs.learn'), icon: 'i-lucide-book-open' },
    { value: 'tab:practice', label: t('tabs.practice'), icon: 'i-lucide-graduation-cap' },
    { value: 'tab:glossary', label: t('tabs.glossary'), icon: 'i-lucide-book-a' },
    { value: 'tab:reference', label: t('tabs.reference'), icon: 'i-lucide-file-text' },
  ]
  if (!appStore.onDevice) {
    base.push(
      { value: 'tab:sources', label: t('tabs.sources'), icon: 'i-lucide-folder-open' },
      { value: 'tab:course-settings', label: t('tabs.settings'), icon: 'i-lucide-sliders-horizontal' },
    )
  }
  return base
})

let offShortcut: (() => void) | null = null
onMounted(() => {
  offShortcut = registerShortcut('mod+k', () => {
    uiStore.commandPaletteOpen = !uiStore.commandPaletteOpen
  })
})
onBeforeUnmount(() => {
  offShortcut?.()
})

const open = computed({
  get: () => uiStore.commandPaletteOpen,
  set: (v: boolean) => {
    uiStore.commandPaletteOpen = v
  },
})

function run(value: string) {
  open.value = false
  if (value === 'nav:home') {
    void router.push({ name: 'home' })
  } else if (value === 'nav:new') {
    void router.push({ name: 'new-course' })
  } else if (value === 'nav:analytics') {
    void router.push({ name: 'analytics' })
  } else if (value === 'nav:settings') {
    void router.push({ name: 'settings' })
  } else if (value === 'nav:library') {
    void router.push('/library')
  } else if (value === 'act:tasks') {
    jobsStore.openDrawer()
  } else if (value === 'act:refresh-tools') {
    void appStore.loadApp(true)
  } else if (value === 'act:theme') {
    void appStore.saveSettings({ theme: appStore.dark ? 'light' : 'dark' })
  } else if (value === 'act:mascot') {
    uiStore.setMascotEnabled(!uiStore.mascotEnabled)
  } else if (value.startsWith('tab:') && activeCourseId.value) {
    const name = value.slice('tab:'.length)
    void router.push({ name, params: { id: activeCourseId.value } })
  } else if (value.startsWith('course:')) {
    const id = value.slice('course:'.length)
    void router.push({ name: 'learn', params: { id } })
  }
}
</script>

<template>
  <Dialog v-model:open="open">
    <DialogBackdrop class="cmd-backdrop" />
    <DialogContent class="cmd-content">
      <DialogTitle class="sr-only">{{ t('command.title') }}</DialogTitle>
      <Command class="cmd-root" @action="run">
        <div class="cmd-input-row">
          <UIcon name="i-lucide-search" class="size-4 text-muted shrink-0" aria-hidden="true" />
          <CommandInput
            class="cmd-input"
            :aria-label="t('command.title')"
            :placeholder="t('command.placeholder')"
          />
          <kbd class="cmd-kbd">Esc</kbd>
        </div>
        <CommandEmpty class="cmd-empty">{{ t('command.empty') }}</CommandEmpty>
        <CommandList class="cmd-list">
          <template v-if="courseTabs.length">
            <CommandGroup class="cmd-group">
              <CommandGroupLabel class="cmd-group-label">
                {{ activeCourse?.short || activeCourse?.title || t('command.thisCourse') }}
              </CommandGroupLabel>
              <CommandItem
                v-for="tab in courseTabs"
                :key="tab.value"
                :value="tab.value"
                class="cmd-item"
              >
                <UIcon :name="tab.icon" class="size-4 text-muted shrink-0" aria-hidden="true" />
                <span class="cmd-item-label">{{ tab.label }}</span>
              </CommandItem>
            </CommandGroup>
            <CommandSeparator class="cmd-sep" />
          </template>
          <CommandGroup v-if="libStore.cards.length" class="cmd-group">
            <CommandGroupLabel class="cmd-group-label">{{ t('command.courses') }}</CommandGroupLabel>
            <CommandItem
              v-for="c in libStore.cards"
              :key="c.id"
              :value="`course:${c.id}`"
              :keywords="[c.short, c.id]"
              class="cmd-item"
            >
              <span class="dot" :style="{ '--course-deco': c.color }"></span>
              <span class="cmd-item-label">{{ c.title }}</span>
              <span v-if="c.short" class="cmd-item-meta mono">{{ c.short }}</span>
            </CommandItem>
          </CommandGroup>
          <CommandSeparator v-if="libStore.cards.length" class="cmd-sep" />
          <CommandGroup class="cmd-group">
            <CommandGroupLabel class="cmd-group-label">{{ t('command.navigation') }}</CommandGroupLabel>
            <CommandItem value="nav:home" class="cmd-item">
              <UIcon name="i-lucide-library" class="size-4 text-muted shrink-0" aria-hidden="true" />
              <span class="cmd-item-label">{{ t('command.home') }}</span>
            </CommandItem>
            <CommandItem v-if="!appStore.onDevice" value="nav:new" class="cmd-item">
              <UIcon name="i-lucide-plus" class="size-4 text-muted shrink-0" aria-hidden="true" />
              <span class="cmd-item-label">{{ t('command.newCourse') }}</span>
            </CommandItem>
            <CommandItem v-if="!appStore.onDevice" value="nav:analytics" class="cmd-item">
              <UIcon name="i-lucide-bar-chart-2" class="size-4 text-muted shrink-0" aria-hidden="true" />
              <span class="cmd-item-label">{{ t('command.analytics') }}</span>
            </CommandItem>
            <CommandItem v-if="!appStore.onDevice" value="nav:settings" class="cmd-item">
              <UIcon name="i-lucide-settings" class="size-4 text-muted shrink-0" aria-hidden="true" />
              <span class="cmd-item-label">{{ t('command.settings') }}</span>
            </CommandItem>
            <CommandItem v-if="!appStore.onDevice" value="nav:library" class="cmd-item">
              <UIcon name="i-lucide-folder-sync" class="size-4 text-muted shrink-0" aria-hidden="true" />
              <span class="cmd-item-label">{{ t('command.switchLibrary') }}</span>
            </CommandItem>
          </CommandGroup>
          <CommandSeparator class="cmd-sep" />
          <CommandGroup class="cmd-group">
            <CommandGroupLabel class="cmd-group-label">{{ t('command.actions') }}</CommandGroupLabel>
            <CommandItem value="act:tasks" class="cmd-item">
              <UIcon name="i-lucide-activity" class="size-4 text-muted shrink-0" aria-hidden="true" />
              <span class="cmd-item-label">{{ t('command.tasks') }}</span>
            </CommandItem>
            <CommandItem v-if="!appStore.onDevice" value="act:refresh-tools" class="cmd-item">
              <UIcon name="i-lucide-refresh-cw" class="size-4 text-muted shrink-0" aria-hidden="true" />
              <span class="cmd-item-label">{{ t('command.refreshTools') }}</span>
            </CommandItem>
            <CommandItem value="act:theme" class="cmd-item">
              <UIcon :name="appStore.dark ? 'i-lucide-sun' : 'i-lucide-moon'" class="size-4 text-muted shrink-0" aria-hidden="true" />
              <span class="cmd-item-label">{{ t('command.toggleTheme') }}</span>
            </CommandItem>
            <CommandItem value="act:mascot" class="cmd-item">
              <UIcon name="i-lucide-sparkles" class="size-4 text-muted shrink-0" aria-hidden="true" />
              <span class="cmd-item-label">{{ t('command.toggleMascot') }}</span>
            </CommandItem>
          </CommandGroup>
        </CommandList>
        <footer class="cmd-foot" aria-hidden="true">
          <span><kbd class="cmd-kbd">↑↓</kbd> {{ t('command.hintMove') }}</span>
          <span><kbd class="cmd-kbd">↵</kbd> {{ t('command.hintOpen') }}</span>
          <span><kbd class="cmd-kbd">Esc</kbd> {{ t('command.hintClose') }}</span>
        </footer>
      </Command>
    </DialogContent>
  </Dialog>
</template>

<style scoped>
.cmd-backdrop {
  position: fixed;
  inset: 0;
  z-index: 950;
  background: var(--scrim);
  backdrop-filter: blur(4px);
  -webkit-backdrop-filter: blur(4px);
  animation: cmd-fade 160ms var(--ease);
}
.cmd-content {
  position: fixed;
  top: min(15vh, 116px);
  left: 50%;
  transform: translateX(-50%);
  z-index: 960;
  width: min(560px, calc(100vw - 24px));
  max-width: none;
  margin: 0;
  padding: 0;
  border-radius: 14px;
  border: 1px solid var(--rule-strong);
  background: var(--surface);
  color: var(--ink);
  box-shadow: var(--shadow-pop);
  overflow: hidden;
  animation: cmd-pop 180ms var(--ease);
}
@keyframes cmd-fade {
  from { opacity: 0; }
}
@keyframes cmd-pop {
  from { opacity: 0; transform: translateX(-50%) translateY(-6px) scale(0.985); }
}
.cmd-root {
  display: flex;
  flex-direction: column;
  width: 100%;
  max-width: none;
  padding: 0;
  gap: 0;
}
.cmd-input-row {
  display: flex;
  align-items: center;
  gap: 10px;
  width: 100%;
  padding: 13px 16px;
  border-bottom: 1px solid var(--rule);
}
.cmd-input {
  flex: 1;
  width: 100%;
  min-width: 0;
  border: 0;
  background: transparent;
  color: var(--ink);
  font: 400 0.95rem/1.4 var(--sans);
  outline: none;
}
.cmd-input::placeholder { color: var(--muted); }
.cmd-kbd {
  padding: 1px 6px;
  border-radius: 5px;
  border: 1px solid var(--rule);
  background: var(--surface-2);
  color: var(--muted);
  font: 500 12px/1.3 var(--sans);
}
.cmd-empty {
  padding: 32px 16px;
  text-align: center;
  color: var(--muted);
  font-size: var(--fs-sm);
}
.cmd-empty:empty,
.cmd-empty[hidden] {
  display: none;
}
.cmd-list {
  width: 100%;
  max-width: none;
  max-height: min(62vh, 460px);
  overflow-y: auto;
  padding: 6px;
}
.cmd-group-label {
  padding: 7px 10px 4px;
  font: 600 11px/1.3 var(--sans);
  color: var(--muted);
  letter-spacing: 0.02em;
}
.cmd-item {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 8px 10px;
  border-radius: 8px;
  cursor: pointer;
  font: 450 var(--fs-ui)/1.35 var(--sans);
  color: var(--ink);
  transition: background-color var(--t-fast);
}
.cmd-item[data-highlighted],
.cmd-item:hover {
  background: var(--surface-2);
}
.cmd-item-label {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.cmd-item-meta {
  font-size: var(--fs-xs);
  color: var(--muted);
}
.cmd-sep {
  height: 1px;
  background: var(--rule);
  margin: 6px 4px;
}
.cmd-foot {
  display: flex;
  align-items: center;
  gap: 14px;
  padding: 8px 14px;
  border-top: 1px solid var(--rule);
  background: color-mix(in srgb, var(--surface-2) 65%, var(--surface));
  font: 450 11.5px/1.2 var(--sans);
  color: var(--muted);
}
.cmd-foot span {
  display: inline-flex;
  align-items: center;
  gap: 5px;
}
@media (prefers-reduced-motion: reduce) {
  .cmd-backdrop, .cmd-content { animation: none; }
}
</style>
