<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { api } from '../../api/client'
import { toast } from '../../stores/toasts'
import { ICONS } from '../icons'

type PolishKind = 'mission_why' | 'mission_goal' | 'mission_constraints' | 'mission' | 'instructions' | 'report' | 'contest' | 'prompt' | 'generic'
const props = withDefaults(defineProps<{
  modelValue: string
  kind?: PolishKind
  courseId?: string
  minLength?: number
  size?: 'xs' | 'sm'
  disabled?: boolean
}>(), { minLength: 12, size: 'xs', disabled: false })
const emit = defineEmits<{ 'update:modelValue': [value: string] }>()
const { locale, t } = useI18n()
const busy = ref(false)
const previous = ref<string | null>(null)
const polishedValue = ref<string | null>(null)
const canPolish = computed(() => props.modelValue.trim().length >= props.minLength && !busy.value && !props.disabled)
watch(() => props.modelValue, (value) => {
  if (polishedValue.value !== null && value !== polishedValue.value) {
    previous.value = null
    polishedValue.value = null
  }
})

async function polish() {
  if (!canPolish.value) return
  busy.value = true
  try {
    const result = await api.polishText({ text: props.modelValue, kind: props.kind, lang: locale.value, course_id: props.courseId })
    if (result.text.trim() !== props.modelValue) {
      previous.value = props.modelValue
      polishedValue.value = result.text
      emit('update:modelValue', result.text)
    }
  } catch {
    toast({ kind: 'error', title: t('ux.polishFailed') })
  } finally {
    busy.value = false
  }
}

function undo() {
  if (previous.value === null) return
  emit('update:modelValue', previous.value)
  previous.value = null
}
</script>

<template>
  <span class="polish-actions">
    <UButton type="button" :size="size" variant="ghost" color="neutral" :disabled="!canPolish" :loading="busy" :title="$t('ux.polishTitle')" @click="polish">
      <component :is="ICONS.sparkle" class="size-4" aria-hidden="true" />
      <span>{{ busy ? $t('ux.polishing') : $t('ux.polish') }}</span>
    </UButton>
    <UButton v-if="previous !== null" type="button" :size="size" variant="ghost" color="neutral" @click="undo">
      <component :is="ICONS.undo" class="size-4" aria-hidden="true" />
      <span>{{ $t('ux.polishUndo') }}</span>
    </UButton>
  </span>
</template>

<style scoped>
.polish-actions { display: inline-flex; align-items: center; gap: .25rem; }
</style>
