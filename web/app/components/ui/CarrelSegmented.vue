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
      <UIcon v-if="item.icon" :name="item.icon" class="size-3.5 shrink-0" aria-hidden="true" />
      <span>{{ item.label }}</span>
    </SegmentedControlItem>
  </SegmentedControl>
</template>

<style scoped>
.c-seg {
  position: relative;
  display: inline-flex;
  align-items: center;
  isolation: isolate;
  padding: 2px;
  border-radius: 9px;
  background: var(--surface-2);
  border: 1px solid var(--rule);
  max-width: 100%;
  overflow-x: auto;
}
.c-seg-ind {
  position: absolute;
  z-index: -1;
  top: var(--segmented-control-indicator-top);
  left: var(--segmented-control-indicator-left);
  width: var(--segmented-control-indicator-width);
  height: var(--segmented-control-indicator-height);
  border-radius: 7px;
  background: var(--surface);
  border: 1px solid var(--rule);
  box-shadow: 0 1px 2px rgb(0 0 0 / 5%);
  transition-property: top, left, width, height;
  transition-duration: 180ms;
  transition-timing-function: var(--ease);
}
.c-seg-ind[data-activation-direction="none"] {
  transition: none;
}
.c-seg-item {
  position: relative;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 5px;
  border: 0;
  background: transparent;
  border-radius: 7px;
  color: var(--muted);
  font: 500 var(--fs-sm)/1.25 var(--sans);
  cursor: pointer;
  white-space: nowrap;
  padding: 4px 10px;
  transition: color var(--t-fast);
}
.c-seg-xs .c-seg-item {
  padding: 3px 9px;
  font-size: var(--fs-xs);
}
.c-seg-item:hover:not([data-disabled]) {
  color: var(--ink);
}
.c-seg-item[data-checked] {
  color: var(--ink);
}
.c-seg-item[data-disabled] {
  opacity: 0.45;
  cursor: not-allowed;
}
@media (pointer: coarse) {
  .c-seg-item {
    min-height: 36px;
    padding: 6px 12px;
  }
}
@media (prefers-reduced-motion: reduce) {
  .c-seg-ind {
    transition: none;
  }
}
</style>
