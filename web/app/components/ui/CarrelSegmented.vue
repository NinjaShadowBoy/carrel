<script setup lang="ts">
import {
  SegmentedControl,
  SegmentedControlIndicator,
  SegmentedControlItem,
} from '@ui-sdk/vue/segmented-control'

export interface SegmentOption {
  value: string
  label: string
  icon?: string
  disabled?: boolean
}

const props = withDefaults(
  defineProps<{
    modelValue: string | null | undefined
    items: SegmentOption[]
    ariaLabel?: string
    ariaLabelledby?: string
    size?: 'xs' | 'sm'
    disabled?: boolean
    name?: string
  }>(),
  {
    size: 'xs',
    disabled: false,
  },
)

const emit = defineEmits<{
  'update:modelValue': [value: string]
}>()

function onValueChange(next: string | null) {
  if (next !== null) emit('update:modelValue', next)
}
</script>

<template>
  <SegmentedControl
    :value="modelValue || null"
    :disabled="disabled"
    :name="name"
    :aria-label="ariaLabel"
    :aria-labelledby="ariaLabelledby"
    class="c-seg"
    :class="[`c-seg-${size}`]"
    @value-change="onValueChange"
  >
    <SegmentedControlIndicator class="c-seg-ind" />
    <SegmentedControlItem
      v-for="item in items"
      :key="item.value"
      :value="item.value"
      :disabled="item.disabled"
      class="c-seg-item"
    >
      <UIcon v-if="item.icon" :name="item.icon" class="c-seg-ico size-3.5" aria-hidden="true" />
      <span>{{ item.label }}</span>
    </SegmentedControlItem>
  </SegmentedControl>
</template>

<style scoped>
/* The track is the paper groove; the moving indicator is the raised chip.
   Items live inside the packaged control's own template, so their styles
   need :deep() to reach the button the child renders. */
.c-seg {
  position: relative;
  display: inline-flex;
  align-items: stretch;
  isolation: isolate;
  padding: var(--r-seg-pad);
  border-radius: var(--r-seg);
  background: var(--surface-2);
  box-shadow: inset 0 0 0 1px var(--rule);
  max-width: 100%;
  overflow-x: auto;
  overscroll-behavior-x: contain;
  scrollbar-width: none;
  -webkit-tap-highlight-color: transparent;
  /* The raised chip; dark needs a step up instead of down. */
  --seg-pill: var(--surface);
}
.c-seg[data-disabled] {
  opacity: 0.55;
}
.c-seg::-webkit-scrollbar {
  display: none;
}
.c-seg-ind {
  position: absolute;
  z-index: -1;
  top: var(--segmented-control-indicator-top);
  left: var(--segmented-control-indicator-left);
  width: var(--segmented-control-indicator-width);
  height: var(--segmented-control-indicator-height);
  border-radius: var(--r-seg-item);
  background: var(--seg-pill);
  box-shadow: var(--shadow-m);
  transition-property: top, left, width, height;
  transition-duration: 200ms;
  transition-timing-function: var(--ease);
}
.c-seg-ind[data-activation-direction='none'] {
  transition: none;
}
.c-seg :deep(.c-seg-item) {
  position: relative;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  min-width: 0;
  border: 0;
  background: transparent;
  border-radius: var(--r-seg-item);
  color: var(--muted);
  font: 500 var(--fs-sm)/1.2 var(--sans);
  letter-spacing: -0.01em;
  white-space: nowrap;
  user-select: none;
  -webkit-tap-highlight-color: transparent;
  cursor: pointer;
  padding: 5px 11px;
  transition: color var(--t-fast), opacity var(--t-fast);
}
.c-seg-xs :deep(.c-seg-item) {
  padding: 4px 10px;
  font-size: var(--fs-xs);
}
.c-seg :deep(.c-seg-item:hover:not([data-disabled]):not([data-checked])) {
  color: var(--ink-2);
}
.c-seg :deep(.c-seg-item[data-checked]) {
  color: var(--ink);
}
.c-seg :deep(.c-seg-item:focus-visible) {
  outline: 2px solid var(--primary);
  outline-offset: -2px;
}
.c-seg :deep(.c-seg-item[data-disabled]) {
  opacity: 0.4;
  cursor: not-allowed;
}
.c-seg-ico {
  flex: none;
  opacity: 0.8;
}
.c-seg :deep(.c-seg-item[data-checked]) .c-seg-ico {
  opacity: 1;
}
@media (pointer: coarse) {
  .c-seg :deep(.c-seg-item) {
    min-height: 38px;
    padding: 8px 14px;
  }
}
@media (prefers-reduced-motion: reduce) {
  .c-seg-ind {
    transition: none;
  }
}
</style>

<style>
/* Scoped rules cannot key off :root, and the chip must step UP from the
   track in dark mode (--surface-3) rather than down (--surface). */
@media (prefers-color-scheme: dark) {
  :root:not([data-theme='light']) .c-seg {
    --seg-pill: var(--surface-3);
  }
}
:root[data-theme='dark'] .c-seg {
  --seg-pill: var(--surface-3);
}
</style>
