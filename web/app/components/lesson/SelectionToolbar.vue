<script setup lang="ts">
// The box that opens over a selected passage: a question field that grows with
// the text, and three ready-made questions while the field is empty.
import { computed, onBeforeUnmount, ref, watch } from 'vue'
import Icon from '../Icon.vue'
import PromptBar from '../ui/PromptBar.vue'
import type { IconName } from '../icons'
import type { ThreadKind } from '~/api/types'

const props = defineProps<{ rect: DOMRect | null }>()
const emit = defineEmits<{ act: [kind: ThreadKind, text: string]; close: [] }>()
/** The question typed so far. The page keeps the passage selected while there is one. */
const text = defineModel<string>({ required: true })

const bar = ref<HTMLElement | null>(null)
const size = ref({ w: 360, h: 84 })
const coarse = typeof window !== 'undefined' && !!window.matchMedia?.('(pointer: coarse)').matches
const typing = computed(() => text.value.trim().length > 0)
const actions: { kind: ThreadKind; icon: IconName }[] = [
  { kind: 'explain', icon: 'explain' },
  { kind: 'diagram', icon: 'diagram' },
  { kind: 'example', icon: 'example' },
]

let ro: ResizeObserver | null = null
watch(bar, (el) => {
  ro?.disconnect()
  if (!el || typeof ResizeObserver === 'undefined') return
  ro = new ResizeObserver(() => { size.value = { w: el.offsetWidth, h: el.offsetHeight } })
  ro.observe(el)
})
onBeforeUnmount(() => ro?.disconnect())

const GAP = 10
const EDGE = 12
const style = computed(() => {
  const r = props.rect
  if (!r || typeof window === 'undefined') return {}
  const { innerWidth: vw, innerHeight: vh } = window
  const left = Math.max(EDGE, Math.min(vw - size.value.w - EDGE, r.left + r.width / 2 - size.value.w / 2))
  // Above the passage it grows upwards, so the text being asked about stays visible.
  if (!coarse && r.top >= 240) {
    const bottom = Math.max(EDGE, vh - r.top + GAP)
    return { left: `${left}px`, bottom: `${bottom}px`, '--composer-max': `${Math.min(vh * 0.4, vh - bottom - 90)}px` }
  }
  const top = Math.max(EDGE, Math.min(vh - size.value.h - EDGE, r.bottom + GAP))
  return { left: `${left}px`, top: `${top}px` }
})

function submit() {
  if (typing.value) emit('act', 'ask', text.value.trim())
}
/** A press on the box itself must not clear the selection in the lesson. */
function keepSelection(ev: MouseEvent) {
  if (!(ev.target as HTMLElement).closest('textarea')) ev.preventDefault()
}
</script>

<template>
  <div
    v-if="rect"
    ref="bar"
    class="seltool fixed z-40 w-[360px] max-w-[calc(100vw-24px)] rounded-[14px] bg-default p-1 font-sans text-highlighted shadow-lg ring ring-default"
    role="group"
    :aria-label="$t('threads.toolbar')"
    :style="style"
    @mousedown.stop="keepSelection"
    @keydown.esc="emit('close')"
  >
    <PromptBar
      v-model="text"
      size="sm"
      :rows="1"
      :label="$t('threads.yourQuestion')"
      :placeholder="$t('threads.askShort')"
      :send-label="$t('threads.send')"
      @submit="submit"
    />
    <div v-if="!typing" class="flex gap-0.5 pt-1">
      <button
        v-for="a in actions"
        :key="a.kind"
        type="button"
        class="inline-flex h-7 flex-1 cursor-pointer items-center justify-center gap-1 rounded-[10px] px-2 text-[12px] leading-none whitespace-nowrap transition-colors duration-150 select-none hover:bg-muted focus-visible:bg-muted pointer-coarse:h-10"
        @click="emit('act', a.kind, '')"
      >
        <Icon :name="a.icon" class="size-3.5" /> {{ $t(`threads.${a.kind}`) }}
      </button>
    </div>
  </div>
</template>
