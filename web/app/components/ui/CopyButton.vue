<script setup lang="ts">
import { ref, onBeforeUnmount } from 'vue'
import { ICONS } from '../icons'

withDefaults(defineProps<{ text: string; label?: string; ariaLabel?: string; size?: 'xs' | 'sm' }>(), { size: 'xs' })
const copied = ref(false)
let timer: ReturnType<typeof setTimeout> | undefined

async function copy(text: string) {
  try {
    if (navigator.clipboard?.writeText) await navigator.clipboard.writeText(text)
    else throw new Error('Clipboard API unavailable')
  } catch {
    const area = document.createElement('textarea')
    area.value = text
    area.setAttribute('readonly', '')
    area.style.position = 'fixed'
    area.style.opacity = '0'
    document.body.appendChild(area)
    area.select()
    document.execCommand('copy')
    area.remove()
  }
  copied.value = true
  if (timer) clearTimeout(timer)
  timer = setTimeout(() => (copied.value = false), 1800)
}

onBeforeUnmount(() => { if (timer) clearTimeout(timer) })
</script>

<template>
  <UButton
    type="button"
    :size="size"
    variant="ghost"
    color="neutral"
    :aria-label="ariaLabel || label || $t('ux.copy')"
    :title="label || $t('ux.copy')"
    @click="copy(text)"
  >
    <span class="copy-swap" aria-hidden="true">
      <Transition name="copy-icon" mode="out-in">
        <component :is="copied ? ICONS.check : ICONS.copy" :key="copied ? 'check' : 'copy'" class="size-4" :class="{ 'is-copied': copied }" />
      </Transition>
    </span>
    <span v-if="label" class="copy-label">{{ copied ? $t('ux.copied') : label }}</span>
  </UButton>
</template>

<style scoped>
.copy-swap { display: inline-flex; }
.is-copied { color: var(--ok); }
.copy-icon-enter-active, .copy-icon-leave-active { transition: opacity 180ms ease, transform 180ms ease; }
.copy-icon-enter-from, .copy-icon-leave-to { opacity: 0; transform: scale(.8); }
.copy-label { margin-left: .35rem; }
@media (prefers-reduced-motion: reduce) { .copy-icon-enter-active, .copy-icon-leave-active { transition: none; } }
</style>
