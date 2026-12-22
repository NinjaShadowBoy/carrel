<script setup lang="ts">
// Smooth drag-and-drop vertical ordering list for `format === 'order'` questions.
// Whole card drags on mouse; grip handle drags on touch without hijacking scroll.
// Keyboard users can press Alt+ArrowUp / Alt+ArrowDown or use the arrow buttons.
import { computed, ref } from 'vue'
import QuestionText from '../QuestionText.vue'
import type { AttemptLang, Question } from '../../api/types'
import { txProps } from './common'
import { arrayMove, usePointerSort } from '../../composables/usePointerSort'

const props = defineProps<{
  q: Pick<Question, 'options'>
  order: number[]
  lang?: AttemptLang
}>()
const emit = defineEmits<{
  'update:order': [next: number[]]
}>()

const listEl = ref<HTMLElement | null>(null)
const opts = computed(() => props.q.options ?? [])
const tp = computed(() => txProps(props.lang))
const draggingFrom = ref<number | null>(null)

const { startDrag } = usePointerSort({
  getContainer: () => listEl.value,
  disabled: () => props.order.length <= 1,
  onActiveChange: (from) => { draggingFrom.value = from },
  onDrop: ({ from, to }) => {
    emit('update:order', arrayMove(props.order, from, to))
  },
})

function move(pos: number, d: number) {
  const tgt = pos + d
  if (tgt < 0 || tgt >= props.order.length) return
  emit('update:order', arrayMove(props.order, pos, tgt))
}

function onKeydown(ev: KeyboardEvent, pos: number) {
  if (!ev.altKey) return
  if (ev.key === 'ArrowUp') {
    ev.preventDefault()
    move(pos, -1)
  } else if (ev.key === 'ArrowDown') {
    ev.preventDefault()
    move(pos, 1)
  }
}
</script>

<template>
  <div class="order-wrap">
    <ol ref="listEl" class="order-list" :class="{ 'is-dragging': draggingFrom !== null }">
      <li
        v-for="(oi, pos) in order"
        :key="oi"
        data-sort-item
        class="order-row"
        tabindex="0"
        @pointerdown="startDrag($event, pos, false)"
        @keydown="onKeydown($event, pos)"
      >
        <span
          class="order-grip"
          :aria-label="$t('exam.dragHint')"
          @pointerdown.stop="startDrag($event, pos, true)"
        >
          <UIcon name="i-lucide-grip-vertical" class="size-4" aria-hidden="true" />
        </span>
        <span class="order-num num">{{ pos + 1 }}</span>
        <span class="order-text"><QuestionText :t="opts[oi]" v-bind="tp" /></span>
        <span class="order-acts" data-no-drag>
          <UButton color="neutral" variant="ghost" square size="xs" icon="i-lucide-chevron-up" :disabled="pos === 0" :aria-label="$t('exam.moveUp')" @click="move(pos, -1)" />
          <UButton color="neutral" variant="ghost" square size="xs" icon="i-lucide-chevron-down" :disabled="pos === order.length - 1" :aria-label="$t('exam.moveDown')" @click="move(pos, 1)" />
        </span>
      </li>
    </ol>
    <p class="order-hint">{{ $t('exam.orderDragHint') }}</p>
  </div>
</template>

<style scoped>
.order-wrap { display: grid; gap: 8px; margin-bottom: 14px; }
.order-wrap .order-list { list-style: none; padding: 0; margin: 0; display: grid; gap: 8px; width: 100%; }

/* Standalone class styles (no parent combinator) so body-mounted drag ghosts match 1:1. */
.order-row {
  display: flex;
  gap: 10px;
  align-items: center;
  width: 100%;
  padding: 11px 12px 11px 8px;
  border: 1px solid var(--rule);
  border-radius: 10px;
  background: var(--surface);
  box-shadow: var(--shadow-xs);
  cursor: grab;
  font: 400 1.02rem/1.5 var(--sans);
  transition: border-color var(--t-fast) var(--ease), background-color var(--t-fast) var(--ease);
}
.order-row:hover { border-color: var(--primary-line); background: color-mix(in srgb, var(--primary-soft) 32%, var(--surface)); }
.order-row:focus-visible { outline: 2px solid var(--primary); outline-offset: 2px; }
.order-row:active { cursor: grabbing; }

.order-grip {
  display: inline-grid;
  place-items: center;
  flex: none;
  width: 24px;
  height: 28px;
  border-radius: 5px;
  color: var(--faint);
  cursor: grab;
  touch-action: none;
  transition: color var(--t-fast) var(--ease), background-color var(--t-fast) var(--ease);
}
.order-row:hover .order-grip { color: var(--muted); }
.order-grip:hover { background: var(--surface-2); color: var(--ink-2); }
.order-num {
  display: inline-grid;
  place-items: center;
  min-width: 24px;
  height: 24px;
  padding: 0 6px;
  flex: none;
  border-radius: 6px;
  border: 1px solid var(--rule-strong);
  background: var(--surface-2);
  font: 600 12px/1 var(--sans);
  color: var(--muted);
}
.order-text { flex: 1; min-width: 0; white-space: pre-wrap; overflow-wrap: break-word; }
.order-text :deep(p) { margin: 0; }
.order-acts { display: flex; gap: 2px; flex: none; }
.order-hint { margin: 0; color: var(--muted); font: 400 var(--fs-xs)/1.5 var(--sans); }

@media (pointer: coarse) {
  .order-grip { min-width: 36px; min-height: 36px; }
  .order-acts :deep(button) { min-width: 44px; min-height: 44px; }
}
@media (prefers-reduced-motion: reduce) {
  .order-row, .order-grip { transition: none; }
}
</style>
