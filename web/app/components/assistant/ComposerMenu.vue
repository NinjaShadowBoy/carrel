<script setup lang="ts">
// Floating slash-command (/) and @course context menu above the assistant composer.
export interface ComposerMenuItem {
  id: string
  label: string
  hint?: string
  icon: string
  badge?: string
}

defineProps<{
  items: ComposerMenuItem[]
  activeIndex: number
  mode: 'slash' | 'mention'
}>()

const emit = defineEmits<{
  pick: [item: ComposerMenuItem]
  hover: [index: number]
}>()
</script>

<template>
  <div class="cm-menu" role="listbox" :aria-label="mode === 'slash' ? 'Commands' : 'Courses'">
    <button
      v-for="(item, idx) in items"
      :key="item.id"
      type="button"
      role="option"
      :aria-selected="idx === activeIndex"
      class="cm-item"
      :class="{ 'is-active': idx === activeIndex }"
      @mouseenter="emit('hover', idx)"
      @mousedown.prevent="emit('pick', item)"
    >
      <UIcon :name="item.icon" class="size-3.5 shrink-0 cm-ico" aria-hidden="true" />
      <span class="cm-label truncate" :class="{ mono: mode === 'slash' }">{{ item.label }}</span>
      <span v-if="item.hint" class="cm-hint truncate">{{ item.hint }}</span>
      <span v-if="item.badge" class="cm-badge">{{ item.badge }}</span>
    </button>
  </div>
</template>

<style scoped>
.cm-menu {
  position: absolute;
  left: 0;
  right: 0;
  bottom: calc(100% + 6px);
  z-index: 20;
  max-height: 230px;
  overflow-y: auto;
  padding: 4px;
  border-radius: 9px;
  border: 1px solid var(--rule-strong);
  background: var(--surface);
  box-shadow: var(--shadow-pop);
  display: flex;
  flex-direction: column;
  gap: 1px;
}
.cm-item {
  display: flex;
  align-items: center;
  gap: 8px;
  width: 100%;
  padding: 6px 9px;
  border: 0;
  border-radius: 6px;
  background: transparent;
  color: var(--ink);
  font: 400 12.5px/1.3 var(--sans);
  text-align: left;
  cursor: pointer;
}
.cm-item.is-active,
.cm-item:hover { background: var(--surface-2); }
.cm-item.is-active .cm-ico { color: var(--primary); }
.cm-ico { color: var(--muted); }
.cm-label { font-weight: 500; flex: 0 1 auto; min-width: 0; max-width: min(150px, 45%); }
.cm-hint { flex: 1; min-width: 0; font-size: 11.5px; color: var(--muted); }
.cm-badge {
  flex: none;
  padding: 1px 5px;
  border-radius: 4px;
  border: 1px solid var(--rule);
  color: var(--muted);
  font: 500 10px/1.2 var(--sans);
}
@media (pointer: coarse) {
  .cm-item { min-height: 44px; padding: 8px 10px; }
}
</style>
