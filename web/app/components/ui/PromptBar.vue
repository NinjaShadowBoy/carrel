<script setup lang="ts">
// Question composer: a rounded field that grows with the text, and a round
// send button that fills in once there is something to send. Visual port of
// Beautiful UI's PromptBar / ChatComposer (MIT, beautifului.dev). Enter
// sends, Shift+Enter starts a new line, Escape emits `cancel`.
import { onMounted, ref } from 'vue'
import { useAutoGrow } from '~/composables/useAutoGrow'
import PolishButton from './PolishButton.vue'

const model = defineModel<string>({ required: true })
const props = withDefaults(
  defineProps<{ id?: string; label?: string; placeholder?: string; sendLabel: string; disabled?: boolean; rows?: number; autofocus?: boolean; size?: 'sm' | 'md'; polishKind?: 'prompt' | 'instructions' | 'generic' }>(),
  { id: undefined, label: undefined, placeholder: undefined, disabled: false, rows: 2, autofocus: false, size: 'md' },
)
const emit = defineEmits<{ submit: []; cancel: [] }>()
const field = ref<HTMLTextAreaElement | null>(null)
useAutoGrow(field, model)

function submit() {
  if (!props.disabled && model.value.trim()) emit('submit')
}
onMounted(() => {
  if (props.autofocus) field.value?.focus()
})
defineExpose({ focus: () => field.value?.focus() })
</script>

<template>
  <form
    class="flex items-end gap-2 border border-default bg-default transition-[border-color] duration-150 focus-within:border-(--ui-border-accented)"
    :class="size === 'sm' ? 'rounded-[12px] p-1.5' : 'rounded-[14px] p-2'"
    @submit.prevent="submit"
  >
    <textarea
      :id="id"
      ref="field"
      v-model="model"
      :rows="rows"
      :aria-label="label"
      :disabled="disabled"
      class="composer-field w-full min-w-0 resize-none bg-transparent px-1.5 py-1 leading-5 text-highlighted outline-none placeholder:text-dimmed disabled:opacity-50 pointer-coarse:text-base"
      :class="size === 'sm' ? 'min-h-9 text-[13px]' : 'min-h-[52px] text-[14px]'"
      :placeholder="placeholder"
      @keydown.enter.exact.prevent="submit"
      @keydown.ctrl.enter.prevent="submit"
      @keydown.esc="emit('cancel')"
    ></textarea>
    <div class="composer-actions">
      <slot name="actions" />
      <PolishButton v-if="polishKind && model.trim().length >= 24" v-model="model" :kind="polishKind" size="xs" :disabled="disabled" />
    </div>
    <button
      type="submit"
      :aria-label="sendLabel"
      :disabled="disabled || !model.trim()"
      class="flex shrink-0 cursor-pointer items-center justify-center rounded-full transition-[background-color,color,transform] duration-200 enabled:active:scale-[0.94] disabled:cursor-default pointer-coarse:size-10"
      :class="[size === 'sm' ? 'size-7' : 'size-8', model.trim() && !disabled ? 'bg-inverted text-inverted' : 'bg-accented text-muted']"
    >
      <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M12 19V5M5 12l7-7 7 7" /></svg>
    </button>
  </form>
</template>

<style scoped>
.composer-field { field-sizing: content; max-height: var(--composer-max, 40vh); }
.composer-actions { display: flex; align-items: center; gap: 4px; flex: 0 0 auto; }
@media (max-width: 420px) { .composer-actions { flex-wrap: wrap; justify-content: flex-end; } }
</style>
