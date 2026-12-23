<script setup lang="ts">
import { computed, ref } from 'vue'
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
import { useAppStore } from '~/stores/app'
import { useLibraryStore } from '~/stores/library'
import { useUiStore } from '~/stores/ui'
import { executeToolCall, getPaletteActions, type ActionContext } from '~/lib/actions'

const { t } = useI18n()
const route = useRoute()
const router = useRouter()
const appStore = useAppStore()
const libStore = useLibraryStore()
const uiStore = useUiStore()
const query = ref('')

const activeCourseId = computed(() => (typeof route.params.id === 'string' ? route.params.id : null))
const activeCourse = computed(() => libStore.cards.find((c) => c.id === activeCourseId.value))
const actionCtx = computed<ActionContext>(() => ({
  router,
  routeName: route.name,
  activeCourseId: activeCourseId.value,
  activeExamInProgress: uiStore.activeExamInProgress,
}))

const paletteActions = computed(() => getPaletteActions(actionCtx.value))
const courseActions = computed(() => paletteActions.value.filter((a) => a.group === 'course'))
const navActions = computed(() => paletteActions.value.filter((a) => a.group === 'nav'))
const utilityActions = computed(() => paletteActions.value.filter((a) => a.group === 'action'))

const open = computed({
  get: () => uiStore.commandPaletteOpen,
  set: (v: boolean) => {
    uiStore.commandPaletteOpen = v
    if (!v) query.value = ''
  },
})

function run(value: string) {
  const q = query.value.trim()
  open.value = false
  // #slice assistant
  if (value === 'ask:carrel') {
    uiStore.openAssistant(q)
    return
  }
  // #end assistant
  if (value.startsWith('course:')) {
    const id = value.slice('course:'.length)
    void executeToolCall('navigate', { page: 'learn', course_id: id }, actionCtx.value)
    return
  }
  if (value === 'act:refresh-tools') {
    void appStore.loadApp(true)
    return
  }
  const entry = paletteActions.value.find((a) => a.value === value)
  if (!entry) return
  if (entry.value === 'act:theme') {
    void executeToolCall(
      'update_settings',
      { theme: appStore.dark ? 'light' : 'dark' },
      actionCtx.value,
    )
    return
  }
  void executeToolCall(entry.tool, entry.args, actionCtx.value)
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
            v-model="query"
            class="cmd-input"
            :aria-label="t('command.title')"
            :placeholder="t('command.placeholder')"
          />
          <kbd class="cmd-kbd">Esc</kbd>
        </div>
        <CommandEmpty class="cmd-empty">{{ t('command.empty') }}</CommandEmpty>
        <CommandList class="cmd-list">
          <!-- #slice assistant -->
          <CommandGroup class="cmd-group">
            <CommandItem
              value="ask:carrel"
              :keywords="['assistant', 'ai', 'chat', 'ask', 'carrel']"
              class="cmd-item"
            >
              <UIcon name="i-lucide-sparkles" class="size-4 text-primary shrink-0" aria-hidden="true" />
              <span class="cmd-item-label">{{ query.trim() ? `${t('command.askCarrel')} “${query.trim()}”` : t('command.askCarrel') }}</span>
              <span class="cmd-item-meta">{{ t('command.askCarrelHint') }}</span>
            </CommandItem>
          </CommandGroup>
          <CommandSeparator class="cmd-sep" />
          <!-- #end assistant -->
          <template v-if="courseActions.length">
            <CommandGroup class="cmd-group">
              <CommandGroupLabel class="cmd-group-label">
                {{ activeCourse?.short || activeCourse?.title || t('command.thisCourse') }}
              </CommandGroupLabel>
              <CommandItem
                v-for="item in courseActions"
                :key="item.value"
                :value="item.value"
                class="cmd-item"
              >
                <UIcon :name="item.icon" class="size-4 text-muted shrink-0" aria-hidden="true" />
                <span class="cmd-item-label">{{ t(item.labelKey) }}</span>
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
            <CommandItem
              v-for="item in navActions"
              :key="item.value"
              :value="item.value"
              class="cmd-item"
            >
              <UIcon :name="item.icon" class="size-4 text-muted shrink-0" aria-hidden="true" />
              <span class="cmd-item-label">{{ t(item.labelKey) }}</span>
            </CommandItem>
          </CommandGroup>
          <CommandSeparator class="cmd-sep" />
          <CommandGroup class="cmd-group">
            <CommandGroupLabel class="cmd-group-label">{{ t('command.actions') }}</CommandGroupLabel>
            <CommandItem
              v-for="item in utilityActions"
              :key="item.value"
              :value="item.value"
              class="cmd-item"
            >
              <UIcon
                :name="item.value === 'act:theme' ? (appStore.dark ? 'i-lucide-sun' : 'i-lucide-moon') : item.icon"
                class="size-4 text-muted shrink-0"
                aria-hidden="true"
              />
              <span class="cmd-item-label">{{ t(item.labelKey) }}</span>
            </CommandItem>
            <CommandItem v-if="!appStore.onDevice" value="act:refresh-tools" class="cmd-item">
              <UIcon name="i-lucide-refresh-cw" class="size-4 text-muted shrink-0" aria-hidden="true" />
              <span class="cmd-item-label">{{ t('command.refreshTools') }}</span>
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
  transition: opacity 130ms var(--ease-out-quint);
}
.cmd-content {
  position: fixed;
  top: min(15vh, 116px);
  top: min(15dvh, 116px);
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
  transition: transform 170ms var(--ease-out-quint), opacity 140ms var(--ease);
}
.cmd-backdrop:is([data-starting-style], [data-ending-style]) {
  opacity: 0;
}
.cmd-content:is([data-starting-style], [data-ending-style]) {
  opacity: 0; transform: translateX(-50%) translateY(-6px) scale(0.985);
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
  padding: 16px 18px;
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
  max-height: min(62dvh, 460px);
  overflow-y: auto;
  padding: 6px;
}
.cmd-group-label {
  padding: 9px 12px 5px;
  font: 600 11px/1.3 var(--sans);
  color: var(--muted);
  letter-spacing: 0.08em;
  text-transform: uppercase;
}
.cmd-item {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 10px 12px;
  border-radius: 8px;
  cursor: pointer;
  font: 450 var(--fs-ui)/1.35 var(--sans);
  color: var(--ink);
  transition: background-color var(--t-fast);
}
.cmd-item:hover {
  background: var(--surface-2);
}
.cmd-item[data-highlighted] {
  background: var(--primary-soft);
  box-shadow: inset 0 0 0 1px var(--primary-line);
}
.cmd-item[data-highlighted]::after {
  content: '↵';
  font: 500 15px/1 var(--sans);
  color: var(--primary);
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
  flex-wrap: wrap;
  gap: 6px 14px;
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
@media (max-width: 480px), (pointer: coarse) {
  .cmd-foot, .cmd-item[data-highlighted]::after { display: none; }
  .cmd-content { top: min(6dvh, 32px); }
  .cmd-list { max-height: min(82dvh - 60px, 460px); }
}
@media (pointer: coarse) {
  .cmd-item { min-height: 44px; }
}
@media (prefers-reduced-motion: reduce) {
  .cmd-backdrop, .cmd-content { transition: none; }
}
</style>
