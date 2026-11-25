<script setup lang="ts">
// Show-more section: a quiet trigger with a chevron, and a panel that opens
// with a height animation. coss ui Collapsible (MIT, cosscom/ui) on Nuxt
// UI's UCollapsible (Reka UI). Like <details open>, `open` can open or close
// it from outside while the learner still toggles it freely.
import { ref, watch } from 'vue'

const props = withDefaults(defineProps<{ label?: string; open?: boolean; tone?: 'muted' | 'primary' | 'strong'; block?: boolean }>(), {
  label: undefined,
  open: undefined,
  tone: 'muted',
})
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
  <!-- The panel stays mounted when closed (hidden="until-found"), so a draft
       typed inside survives and find-in-page still opens it. -->
  <UCollapsible :open="state" :unmount-on-hide="false" @update:open="set">
    <button
      type="button"
      class="group -mx-1 flex max-w-full cursor-pointer items-center gap-1.5 rounded-[6px] px-1 py-1 text-left text-sm outline-none focus-visible:ring-2 focus-visible:ring-primary pointer-coarse:min-h-10"
      :class="[tones[tone], block && 'w-full justify-between']"
    >
      <slot name="label">{{ label }}</slot>
      <UIcon name="i-lucide-chevron-down" class="size-4 shrink-0 transition-transform duration-200 group-data-[state=open]:rotate-180 motion-reduce:transition-none" />
    </button>
    <template #content>
      <div class="disclosure-grid" :class="{ 'is-open': state }"><div class="disclosure-content"><div class="pt-2"><slot /></div></div></div>
    </template>
  </UCollapsible>
</template>

<style scoped>
.disclosure-grid { display: grid; grid-template-rows: 0fr; opacity: 0; transition: grid-template-rows 220ms ease, opacity 180ms ease; }
.disclosure-grid.is-open { grid-template-rows: 1fr; opacity: 1; }
.disclosure-content { min-height: 0; overflow: hidden; }
@media (prefers-reduced-motion: reduce) { .disclosure-grid { transition: none; } }
</style>
