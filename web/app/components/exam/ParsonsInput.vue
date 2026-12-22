<script setup lang="ts">
// Smooth 2D pointer-based drag-and-drop Parsons problem builder (logic in useParsonsDrag).
import { computed, ref } from 'vue'
import Tx from '../Tx.vue'
import type { AttemptLang, ParsonsLine, Question } from '../../api/types'
import { txProps } from './common'
import { PARSONS_INDENT_PX, PARSONS_MAX_INDENT, useParsonsDrag } from '../../composables/useParsonsDrag'

const props = defineProps<{
  q: Question
  placed: ParsonsLine[]
  lang?: AttemptLang
}>()
const emit = defineEmits<{
  'update:placed': [list: ParsonsLine[]]
}>()

const opts = computed(() => props.q.options ?? [])
const tp = computed(() => txProps(props.lang))
const available = computed(() =>
  opts.value.map((_, i) => i).filter((i) => !props.placed.some((e) => e.line === i)),
)

const solutionZoneEl = ref<HTMLElement | null>(null)
const solutionListEl = ref<HTMLElement | null>(null)
const poolZoneEl = ref<HTMLElement | null>(null)

const {
  dragSource,
  overZone,
  insertIndex,
  previewIndent,
  insertLineTop,
  addLine,
  removeLine,
  moveLine,
  indentLine,
  shouldSuppressClick,
  beginDrag,
} = useParsonsDrag({
  useIndent: () => Boolean(props.q.indent),
  getPlaced: () => props.placed,
  setPlaced: (list) => emit('update:placed', list),
  solutionZoneEl,
  solutionListEl,
  poolZoneEl,
})

function onPoolClick(lineIdx: number) {
  if (shouldSuppressClick()) return
  addLine(lineIdx)
}

function onLineKeydown(ev: KeyboardEvent, pos: number) {
  if (!ev.altKey) return
  if (ev.key === 'ArrowUp') {
    ev.preventDefault()
    moveLine(pos, -1)
  } else if (ev.key === 'ArrowDown') {
    ev.preventDefault()
    moveLine(pos, 1)
  } else if (props.q.indent && ev.key === 'ArrowRight') {
    ev.preventDefault()
    indentLine(pos, 1)
  } else if (props.q.indent && ev.key === 'ArrowLeft') {
    ev.preventDefault()
    indentLine(pos, -1)
  } else if (ev.key === 'Backspace' || ev.key === 'Delete') {
    ev.preventDefault()
    removeLine(pos)
  }
}
</script>

<template>
  <div class="parsons" :class="{ 'is-dragging': dragSource !== null }">
    <div class="p-head">
      <p class="p-label">{{ $t('exam.parsons.solution') }}</p>
      <span v-if="q.indent && dragSource !== null && overZone === 'solution'" class="p-indent-pill num">
        {{ $t('exam.parsons.indentLevel', { n: previewIndent }) }}
      </span>
    </div>

    <div
      ref="solutionZoneEl"
      class="p-solution-zone"
      :class="{
        'is-empty': !placed.length,
        'is-drop-active': dragSource === 'pool' && overZone === 'solution',
        'has-guides': Boolean(q.indent && (placed.length || (dragSource === 'pool' && overZone === 'solution'))),
      }"
      :style="q.indent && dragSource !== null && overZone === 'solution' ? { '--guide-x': `${previewIndent * PARSONS_INDENT_PX}px` } : undefined"
    >
      <span
        v-if="q.indent && dragSource !== null && overZone === 'solution'"
        class="p-indent-guide"
        aria-hidden="true"
      />
      <div
        v-if="dragSource === 'pool' && overZone === 'solution' && insertIndex !== null && placed.length"
        class="p-insert-bar"
        :style="{
          top: `${insertLineTop}px`,
          left: `${q.indent ? previewIndent * PARSONS_INDENT_PX : 0}px`,
        }"
        aria-hidden="true"
      />

      <p v-if="!placed.length" class="p-empty">{{ $t('exam.parsons.emptySolution') }}</p>
      <ol v-else ref="solutionListEl" class="p-list">
        <li
          v-for="(entry, pos) in placed"
          :key="entry.line"
          data-parsons-item
          class="p-line"
          tabindex="0"
          :style="{ marginLeft: `${q.indent ? entry.indent * PARSONS_INDENT_PX : 0}px` }"
          @pointerdown="beginDrag($event, 'solution', { pos, line: entry.line, baseIndent: entry.indent }, false)"
          @keydown="onLineKeydown($event, pos)"
        >
          <span
            class="p-grip"
            :aria-label="$t('exam.dragHint')"
            @pointerdown.stop="beginDrag($event, 'solution', { pos, line: entry.line, baseIndent: entry.indent }, true)"
          >
            <UIcon name="i-lucide-grip-vertical" class="size-3.5" aria-hidden="true" />
          </span>
          <span class="p-n num">{{ pos + 1 }}</span>
          <code class="p-code"><Tx literal :t="opts[entry.line]" v-bind="tp" /></code>
          <span class="p-acts" data-no-drag>
            <UButton color="neutral" variant="ghost" square size="xs" icon="i-lucide-chevron-up" :disabled="pos === 0" :aria-label="$t('exam.moveUp')" @click="moveLine(pos, -1)" />
            <UButton color="neutral" variant="ghost" square size="xs" icon="i-lucide-chevron-down" :disabled="pos === placed.length - 1" :aria-label="$t('exam.moveDown')" @click="moveLine(pos, 1)" />
            <template v-if="q.indent">
              <UButton color="neutral" variant="ghost" square size="xs" icon="i-lucide-indent-decrease" :disabled="entry.indent <= 0" :aria-label="$t('exam.parsons.dedent')" @click="indentLine(pos, -1)" />
              <UButton color="neutral" variant="ghost" square size="xs" icon="i-lucide-indent-increase" :disabled="entry.indent >= PARSONS_MAX_INDENT" :aria-label="$t('exam.parsons.indent')" @click="indentLine(pos, 1)" />
            </template>
            <UButton color="neutral" variant="ghost" square size="xs" icon="i-lucide-x" :aria-label="$t('exam.parsons.removeLine')" @click="removeLine(pos)" />
          </span>
        </li>
      </ol>
    </div>

    <div class="p-head p-pool-head">
      <p class="p-label">{{ $t('exam.parsons.pool') }}</p>
      <span v-if="dragSource === 'solution' && overZone === 'pool'" class="p-remove-pill">
        {{ $t('exam.parsons.dropToRemove') }}
      </span>
    </div>

    <div
      ref="poolZoneEl"
      class="p-pool-zone"
      :class="{
        'is-empty': !available.length,
        'is-remove-active': dragSource === 'solution' && overZone === 'pool',
      }"
    >
      <p v-if="!available.length" class="p-empty">{{ $t('exam.parsons.poolDone') }}</p>
      <div v-else class="p-pool">
        <button
          v-for="oi in available"
          :key="oi"
          type="button"
          data-parsons-item
          class="p-pool-line"
          :aria-label="$t('exam.parsons.addLine')"
          @click="onPoolClick(oi)"
          @pointerdown="beginDrag($event, 'pool', { line: oi, baseIndent: 0 }, false)"
        >
          <span
            class="p-grip"
            aria-hidden="true"
            @pointerdown.stop="beginDrag($event, 'pool', { line: oi, baseIndent: 0 }, true)"
          >
            <UIcon name="i-lucide-grip-vertical" class="size-3.5" />
          </span>
          <code class="p-code"><Tx literal :t="opts[oi]" v-bind="tp" /></code>
          <UIcon name="i-lucide-plus" class="p-plus size-3.5" aria-hidden="true" />
        </button>
      </div>
    </div>

    <p class="p-hints">
      {{ $t('exam.parsons.dragHint') }}
      <template v-if="q.indent"> {{ $t('exam.parsons.indentHint') }}</template>
      {{ ' ' }}{{ $t('exam.parsons.distractorHint') }}
    </p>
  </div>
</template>

<style scoped>
.parsons { display: grid; gap: 8px; margin-bottom: 14px; min-width: 0; }
.p-head { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
.p-pool-head { margin-top: 6px; }
.p-label { margin: 0; font: 600 var(--fs-sm) var(--sans); color: var(--muted); }
.p-indent-pill {
  padding: 2px 8px; border-radius: 999px;
  background: var(--primary-soft); border: 1px solid var(--primary-line);
  color: var(--primary); font: 600 11px/1.2 var(--mono);
}
.p-remove-pill {
  padding: 2px 8px; border-radius: 999px;
  background: var(--bad-soft); border: 1px solid color-mix(in srgb, var(--bad) 30%, var(--rule));
  color: var(--bad); font: 600 11px/1.2 var(--sans);
}
.p-solution-zone {
  position: relative;
  min-height: 58px;
  padding: 8px;
  border: 1.5px dashed var(--rule-strong);
  border-radius: var(--radius-m);
  background: color-mix(in srgb, var(--surface-2) 65%, var(--surface));
  transition: border-color var(--t-fast) var(--ease), background-color var(--t-fast) var(--ease);
}
.p-solution-zone.has-guides {
  background-image: repeating-linear-gradient(
    to right,
    transparent 0,
    transparent 19px,
    color-mix(in srgb, var(--rule) 75%, transparent) 19px,
    color-mix(in srgb, var(--rule) 75%, transparent) 20px
  );
  background-position: 8px 0;
  background-size: 140px 100%;
  background-repeat: no-repeat;
}
.p-solution-zone.is-drop-active {
  border-color: var(--primary);
  background-color: color-mix(in srgb, var(--primary-soft) 72%, var(--surface));
}
.p-indent-guide {
  position: absolute; top: 6px; bottom: 6px; left: calc(8px + var(--guide-x, 0px));
  width: 2px; border-radius: 999px; background: var(--primary); opacity: 0.65;
  pointer-events: none; transition: left 90ms var(--ease-out-quint);
}
.p-insert-bar {
  position: absolute; right: 8px; height: 2px; margin: 0 8px;
  background: var(--primary); border-radius: 999px; pointer-events: none; z-index: 4;
  transition: top 90ms var(--ease-out-quint), left 90ms var(--ease-out-quint);
}
.p-insert-bar::before {
  content: ''; position: absolute; left: -4px; top: -3px;
  width: 8px; height: 8px; border-radius: 999px; background: var(--primary);
}
.p-pool-zone {
  padding: 6px; border: 1.5px dashed transparent; border-radius: var(--radius-m);
  transition: border-color var(--t-fast) var(--ease), background-color var(--t-fast) var(--ease);
}
.p-pool-zone.is-remove-active {
  border-color: color-mix(in srgb, var(--bad) 55%, var(--rule));
  background: var(--bad-soft);
}
.p-empty { margin: 0; padding: 12px 14px; color: var(--muted); font: 400 var(--fs-sm)/1.5 var(--sans); text-align: center; }
.p-list { position: relative; list-style: none; margin: 0; padding: 0; display: grid; gap: 6px; }
/* Standalone class styles so body-mounted drag ghosts match 1:1. */
.p-line {
  display: flex; align-items: center; gap: 8px; padding: 7px 8px;
  border: 1px solid var(--rule-strong); border-radius: var(--radius);
  background: var(--surface); box-shadow: var(--shadow-xs); cursor: grab;
  transition: border-color var(--t-fast) var(--ease), margin-left 110ms var(--ease-out-quint);
}
.p-line:hover { border-color: var(--primary-line); }
.p-line:focus-visible { outline: 2px solid var(--primary); outline-offset: 2px; }
.p-line:active { cursor: grabbing; }
.p-grip {
  display: inline-grid; place-items: center; flex: none; width: 20px; height: 24px;
  color: var(--faint); cursor: grab; touch-action: none; border-radius: 4px;
  transition: color var(--t-fast) var(--ease), background-color var(--t-fast) var(--ease);
}
.p-line:hover .p-grip, .p-pool-line:hover .p-grip { color: var(--muted); }
.p-grip:hover { background: var(--surface-2); color: var(--ink-2); }
.p-n { flex: none; min-width: 18px; color: var(--muted); font: 600 var(--fs-xs) var(--mono); }
.p-code { flex: 1; min-width: 0; white-space: pre; overflow-x: auto; scrollbar-width: thin; font: 400 .875rem/1.55 var(--mono); color: var(--ink); }
.p-code :deep(p) { margin: 0; display: inline; }
.p-acts { flex: none; display: flex; flex-wrap: nowrap; justify-content: flex-end; gap: 2px; }
.p-pool { display: grid; gap: 6px; }
.p-pool-line {
  display: flex; align-items: center; gap: 8px; width: 100%; min-height: 38px;
  padding: 6px 10px 6px 8px; border: 1px solid var(--rule-strong); border-radius: var(--radius);
  background: var(--surface); box-shadow: var(--shadow-xs); color: var(--ink);
  text-align: left; cursor: grab;
  transition: border-color var(--t-fast) var(--ease), background-color var(--t-fast) var(--ease);
}
.p-pool-line:hover { border-color: var(--primary-line); background: color-mix(in srgb, var(--primary-soft) 35%, var(--surface)); }
.p-pool-line:active { cursor: grabbing; }
.p-plus { flex: none; color: var(--muted); }
.p-pool-line:hover .p-plus { color: var(--primary); }
.p-hints { margin: 0; color: var(--muted); font: 400 var(--fs-xs)/1.5 var(--sans); }
@media (pointer: coarse), (max-width: 640px) {
  .p-line { flex-wrap: wrap; padding: 8px; }
  .p-line .p-code { flex: 1 1 calc(100% - 56px); }
  .p-acts { flex: 1 0 100%; max-width: none; justify-content: flex-end; padding-top: 6px; border-top: 1px dashed var(--rule); gap: 4px; }
  .p-acts :deep(button) { min-width: 44px; min-height: 44px; }
  .p-grip { min-width: 32px; min-height: 32px; }
  .p-pool-line { min-height: 44px; }
}
@media (prefers-reduced-motion: reduce) {
  .p-solution-zone, .p-pool-zone, .p-line, .p-indent-guide, .p-insert-bar { transition: none; }
}
</style>
