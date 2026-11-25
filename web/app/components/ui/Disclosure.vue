<script setup lang="ts">
// Show-more section backed by @ui-sdk/vue/collapsible with hidden="until-found"
// so drafts stay mounted and browser Find-in-Page opens closed sections cleanly.
import { ref, watch } from 'vue'
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from '@ui-sdk/vue/collapsible'

const props = withDefaults(
  defineProps<{ label?: string; open?: boolean; tone?: 'muted' | 'primary' | 'strong'; block?: boolean }>(),
  {
    label: undefined,
    open: undefined,
    tone: 'muted',
  },
)
const emit = defineEmits<{ 'update:open': [open: boolean] }>()

const state = ref(!!props.open)
watch(
  () => props.open,
  (v) => {
    if (v !== undefined) state.value = v
  },
)
function set(v: boolean) {
  state.value = v
  emit('update:open', v)
}

const tones = {
  muted: 'text-muted hover:text-highlighted',
  primary: 'text-primary font-medium hover:underline',
  strong: 'text-highlighted font-medium',
}
</script>

<template>
  <Collapsible :open="state" @open-change="set">
    <CollapsibleTrigger
      class="disc-trig -mx-1 flex max-w-full cursor-pointer items-center gap-1.5 rounded-[6px] px-1 py-1 text-left text-sm outline-none focus-visible:ring-2 focus-visible:ring-primary pointer-coarse:min-h-10"
      :class="[tones[tone], block && 'w-full justify-between']"
    >
      <slot name="label">{{ label }}</slot>
      <UIcon name="i-lucide-chevron-down" class="disc-chev size-4 shrink-0" aria-hidden="true" />
    </CollapsibleTrigger>
    <CollapsiblePanel hidden-until-found class="disc-panel">
      <div class="pt-2"><slot /></div>
    </CollapsiblePanel>
  </Collapsible>
</template>

<style scoped>
.disc-chev {
  transition: transform 200ms var(--ease);
}
.disc-trig[data-open] .disc-chev {
  transform: rotate(180deg);
}
.disc-panel {
  height: var(--collapsible-panel-height);
  overflow: hidden;
  transition: height 200ms var(--ease);
}
.disc-panel[data-starting-style],
.disc-panel[data-ending-style] {
  height: 0;
}
@media (prefers-reduced-motion: reduce) {
  .disc-chev,
  .disc-panel {
    transition: none;
  }
}
</style>
