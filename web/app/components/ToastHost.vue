<script setup lang="ts">
import InlineText from './ui/InlineText.vue'
import { h, watch } from 'vue'
import { useRouter } from 'vue-router'
import { useUiStore, type Toast } from '~/stores/ui'

function message(text?: string) {
  if (!text) return text
  return () => h(InlineText, { text })
}

const router = useRouter()
const nuxt = useToast()
const uiStore = useUiStore()
const shown = new Set<number>()

function follow(x: Toast) {
  if (x.link?.action) x.link.action()
  else if (x.link?.to) void router.push(x.link.to)
  uiStore.dismissToast(x.id)
}

watch(
  () => uiStore.toasts.map((x) => x.id).join(','),
  () => {
    const live = new Set(uiStore.toasts.map((x) => x.id))
    for (const x of uiStore.toasts) {
      if (shown.has(x.id)) continue
      shown.add(x.id)
      nuxt.add({
        id: x.id,
        title: message(x.title),
        description: message(x.body),
        color: x.kind === 'error' ? 'error' : x.kind === 'ok' ? 'success' : 'neutral',
        icon:
          x.kind === 'error'
            ? 'i-lucide-circle-alert'
            : x.kind === 'ok'
              ? 'i-lucide-circle-check'
              : 'i-lucide-info',
        duration: x.kind === 'error' ? 0 : 4500,
        actions: x.link
          ? [{ label: x.link.label, color: 'neutral', variant: 'outline', size: 'xs', onClick: () => follow(x) }]
          : undefined,
        'onUpdate:open': (open: boolean) => {
          if (!open) uiStore.dismissToast(x.id)
        },
      })
    }
    for (const id of [...shown]) {
      if (!live.has(id)) {
        shown.delete(id)
        nuxt.remove(id)
      }
    }
  },
  { immediate: true },
)
</script>

<template>
  <span class="hidden"></span>
</template>
