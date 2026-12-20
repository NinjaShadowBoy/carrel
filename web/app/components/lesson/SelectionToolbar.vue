<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue'
import {
  Toolbar,
  ToolbarButton,
  ToolbarInput,
  ToolbarSeparator,
} from '@ui-sdk/vue/toolbar'
import Icon from '../Icon.vue'
import type { IconName } from '../icons'
import type { ThreadKind } from '~/api/types'

const props = defineProps<{ rect: DOMRect | null; quote: string }>()
const emit = defineEmits<{ act: [kind: ThreadKind, text: string]; close: [] }>()

const text = ref('')
const bar = ref<HTMLElement | null>(null)
const width = ref(0)
const coarse = typeof window !== 'undefined' && window.matchMedia('(pointer: coarse)').matches
const typing = computed(() => text.value.trim().length > 0)
const actions: { kind: ThreadKind; icon: IconName }[] = [
  { kind: 'explain', icon: 'explain' },
  { kind: 'diagram', icon: 'diagram' },
  { kind: 'example', icon: 'example' },
]

watch(
  () => props.rect,
  () => {
    text.value = ''
  },
)

let ro: ResizeObserver | null = null
watch(bar, (el) => {
  ro?.disconnect()
  if (!el) return
  ro = new ResizeObserver(() => {
    width.value = el.offsetWidth
  })
  ro.observe(el)
})
onBeforeUnmount(() => ro?.disconnect())

const style = computed(() => {
  const r = props.rect
  if (!r || typeof window === 'undefined') return {}
  const w = Math.min(width.value || 360, window.innerWidth - 24)
  const left = Math.max(12, Math.min(window.innerWidth - w - 12, r.left + r.width / 2 - w / 2))
  const below = coarse || r.top < 120
  return below
    ? { left: `${left}px`, top: `${r.bottom + 10}px` }
    : { left: `${left}px`, top: `${r.top - 10}px`, transform: 'translateY(-100%)' }
})

function submit() {
  if (typing.value) emit('act', 'ask', text.value.trim())
}
const ease = 'ease-[cubic-bezier(0.23,1,0.32,1)]'
</script>

<template>
  <div
    v-if="rect"
    ref="bar"
    class="seltool fixed z-40 w-fit max-w-[calc(100vw-24px)] overflow-x-auto [scrollbar-width:none] rounded-full bg-default p-1 font-sans text-highlighted shadow-lg ring ring-default"
    :style="style"
    @mousedown.stop
    @keydown.esc="emit('close')"
  >
    <Toolbar
      class="flex h-7 items-center gap-0.5"
      :aria-label="$t('threads.toolbar')"
    >
      <form class="flex h-7 min-w-0 items-center" @submit.prevent="submit">
        <span class="ps-2 text-dimmed"><Icon name="ask" class="size-3.5" /></span>
        <ToolbarInput
          v-model="text"
          :aria-label="$t('threads.yourQuestion')"
          :placeholder="$t('threads.askShort')"
          class="h-7 bg-transparent ps-2 pe-2.5 text-[12.5px] text-highlighted outline-none transition-[width] duration-300 placeholder:text-dimmed max-w-[calc(100vw-110px)]"
          :class="[ease, typing ? 'w-[220px] sm:w-[280px]' : 'w-[104px] sm:w-[140px]']"
        />
      </form>

      <div
        class="flex min-w-0 items-center gap-0.5 overflow-hidden transition-[max-width,opacity,transform] duration-300"
        :class="[ease, typing ? 'max-w-0 -translate-x-2 opacity-0 pointer-events-none' : 'max-w-[320px] opacity-100']"
        :aria-hidden="typing"
      >
        <ToolbarSeparator class="mx-1 h-4 w-px shrink-0 bg-(--ui-border-accented)" />
        <ToolbarButton
          v-for="a in actions"
          :key="a.kind"
          :disabled="typing"
          :focusable-when-disabled="false"
          class="inline-flex h-7 shrink-0 cursor-pointer items-center gap-1 rounded-full px-2.5 text-[12px] leading-none whitespace-nowrap text-highlighted transition-[background-color,transform] duration-150 select-none hover:bg-muted active:scale-[0.96] focus-visible:bg-muted"
          @click="emit('act', a.kind, '')"
        >
          <Icon :name="a.icon" class="size-3.5" /> {{ $t(`threads.${a.kind}`) }}
        </ToolbarButton>
      </div>

      <div
        class="flex min-w-0 items-center overflow-hidden transition-[max-width,opacity,transform] duration-300"
        :class="[ease, typing ? 'max-w-[32px] scale-100 opacity-100' : 'max-w-0 scale-[0.88] opacity-0 pointer-events-none']"
      >
        <ToolbarButton
          :aria-label="$t('threads.send')"
          :disabled="!typing"
          :focusable-when-disabled="false"
          class="flex size-7 shrink-0 cursor-pointer items-center justify-center rounded-full bg-inverted text-inverted transition-[opacity,transform] duration-200 active:scale-[0.94]"
          @click="submit"
        >
          <Icon name="send" class="size-3.5" />
        </ToolbarButton>
      </div>
    </Toolbar>
  </div>
</template>
