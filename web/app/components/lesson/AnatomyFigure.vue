<script setup lang="ts">
// A mechanism shown as solid objects on one floor. The reader steps through
// it: contents rise and fall, states change colour, active links flow.
import { computed, ref } from 'vue'
import { STATES, type AnatomyModel, type Part, type State } from '../../lib/anatomy/model'
import { drawScene, wrap } from '../../lib/anatomy/scene'
import { Solid } from '../../lib/anatomy/solid'
import QuestionText from '../QuestionText.vue'

const props = defineProps<{ model: AnatomyModel }>()
const step = ref(0)
const pinned = ref<number | null>(null)
const selected = ref<string | null>(null)
const scene = computed(() => drawScene(props.model))
const current = computed(() => props.model.steps[step.value]!)
const before = computed(() => pinned.value ?? (step.value ? step.value - 1 : null))
const used = computed(() => STATES.filter(s => props.model.steps.some(q => Object.values(q.states).includes(s))))
const counters = computed(() => props.model.parts.filter(p => props.model.steps.some(s => p.id in s.values)))

const STATE_COLOUR: Record<State, string> = {
  focus: 'var(--diag-cat-4)', ok: 'var(--diag-ok)', warn: 'var(--diag-warn)', danger: 'var(--diag-bad)', off: 'var(--diag-rule-strong)',
}
// With states, colour means state. Without them, each part has its own colour.
function colour(part: Part) {
  if (used.value.length) {
    const state = current.value.states[part.id]
    return state ? STATE_COLOUR[state] : 'var(--diag-cat-1)'
  }
  return `var(--diag-cat-${props.model.parts.indexOf(part) % 6 + 1})`
}
const value = (id: string) => current.value.values[id]
const shown = (n: number) => `${n.toLocaleString()}${props.model.unit ? ` ${props.model.unit}` : ''}`
function delta(id: string) {
  if (before.value === null) return ''
  const change = (value(id) ?? 0) - (props.model.steps[before.value]!.values[id] ?? 0)
  return change ? `${change > 0 ? '+' : '−'}${Number(Math.abs(change).toPrecision(10)).toLocaleString()}` : ''
}
</script>

<template>
  <figure class="anatomy no-anchor">
    <header>
      <strong>{{ model.title }}</strong>
      <UButton size="xs" color="neutral" variant="outline" :aria-pressed="pinned !== null" @click="pinned = pinned === null ? step : null">
        {{ pinned === null ? $t('anatomy.pin') : $t('anatomy.from', { label: model.steps[pinned]!.label }) }}
      </UButton>
    </header>
    <div class="plate">
      <svg :viewBox="scene.viewBox" :style="{ maxWidth: scene.width + 'px', minWidth: Math.min(scene.width, 520) * .8 + 'px' }" role="img" :aria-label="`${model.title}. ${current.label}`">
        <path class="shadow" :d="scene.shadow" />
        <Solid :paths="scene.floor" class="ground" tone="lo" />
        <g v-for="l in scene.links" :key="l.link.id" class="link" :class="{ on: current.flow.includes(l.link.id) }">
          <path class="wire" :d="l.line" />
          <path class="tip" :d="l.head" />
        </g>
        <g v-for="d in scene.parts" :key="d.part.id" class="part" :data-part="d.part.id" :style="{ '--channel': colour(d.part) }"
          :class="{ off: current.states[d.part.id] === 'off' }">
          <path class="spot" :class="{ on: selected === d.part.id || (current.states[d.part.id] && current.states[d.part.id] !== 'off') }" :d="d.floor" />
          <Solid v-for="(piece, i) in d.body" :key="i" :paths="piece.paths" :class="{ paint: piece.paint }" />
          <path v-for="(lamp, i) in d.lamps" :key="'l' + i" class="lamp" :class="{ on: current.states[d.part.id] !== 'off' }" :d="lamp" />
          <Solid v-for="(token, i) in d.tokens" :key="'t' + i" :paths="token" class="paint token" :class="{ gone: i >= (value(d.part.id) ?? 0) }" />
          <Solid v-if="scene.fill(d.part, (value(d.part.id) ?? 0) / d.part.max)" :paths="scene.fill(d.part, (value(d.part.id) ?? 0) / d.part.max)!" class="paint" />
          <path v-if="d.glass" class="iso-line glass" :d="d.glass" />
        </g>
        <g v-for="d in scene.parts" :key="'n' + d.part.id" class="name">
          <text v-for="(line, i) in wrap(d.part.label)" :key="i" :x="d.name[0]" :y="d.name[1] + 9 + i * 13" text-anchor="middle">{{ line }}</text>
        </g>
        <g v-for="l in scene.links" :key="'k' + l.link.id" class="flow" :class="{ on: current.flow.includes(l.link.id) }">
          <text v-for="(line, i) in l.link.label ? wrap(l.link.label, 14) : []" :key="i" :x="l.label[0]" :y="l.label[1] + i * 12"
            :text-anchor="l.anchor">{{ line }}</text>
        </g>
      </svg>
    </div>
    <div class="legend">
      <button v-for="part in counters" :key="part.id" type="button" :style="{ '--channel': colour(part) }" :aria-pressed="selected === part.id"
        @click="selected = selected === part.id ? null : part.id">
        <span>{{ part.label }}</span>
        <strong>{{ value(part.id) === undefined ? '–' : shown(value(part.id)!) }} <small v-if="delta(part.id)">{{ delta(part.id) }}</small></strong>
      </button>
      <ul v-if="used.length" class="states">
        <li v-for="s in used" :key="s" :style="{ '--channel': STATE_COLOUR[s] }">{{ model.legend[s] ?? $t(`anatomy.state.${s}`) }}</li>
      </ul>
    </div>
    <figcaption>
      <div class="controls">
        <UButton color="neutral" variant="outline" icon="i-lucide-chevron-left" :aria-label="$t('common.previous')" :disabled="!step" @click="step--" />
        <USlider v-model="step" :min="0" :max="model.steps.length - 1" :step="1" :aria-label="$t('anatomy.step')" :aria-valuetext="current.label" />
        <UButton color="neutral" variant="outline" icon="i-lucide-chevron-right" :aria-label="$t('common.next')" :disabled="step === model.steps.length - 1" @click="step++" />
      </div>
      <div aria-live="polite">
        <strong><span class="num">{{ step + 1 }} / {{ model.steps.length }}</span>{{ current.label }}</strong>
        <QuestionText :t="current.detail" />
      </div>
    </figcaption>
  </figure>
</template>

<style scoped>
.anatomy { margin: 1.4em 0; border-radius: var(--radius-l); border: 1px solid var(--rule); background: var(--diag-bg); font: 450 .94rem/1.5 var(--sans); overflow: hidden; overflow-wrap: anywhere; }
header, .controls { display: flex; justify-content: space-between; align-items: center; gap: 12px; }
header { padding: 10px 16px; flex-wrap: wrap; border-bottom: 1px solid var(--rule); }
.plate { overflow-x: auto; padding: 8px; background: radial-gradient(var(--diag-rule) .8px, transparent 1px) center / 14px 14px; }
svg { display: block; margin: auto; width: 100%; }
.shadow { fill: var(--diag-ink); filter: blur(7px); opacity: .12; }
.anatomy :deep(.iso-solid) { --paint: var(--diag-muted); }
.anatomy :deep(.paint) { --paint: var(--channel); }
.anatomy :deep(.iso-fill) { fill: var(--diag-bg); }
.anatomy :deep(.iso-top) { fill: color-mix(in srgb, var(--paint) 12%, var(--diag-bg)); }
.anatomy :deep(.ground .iso-top) { fill: color-mix(in srgb, var(--diag-muted) 5%, var(--diag-bg)); }
.anatomy :deep(.paint .iso-top) { fill: color-mix(in srgb, var(--paint) 75%, var(--diag-bg)); }
.anatomy :deep(.iso-shade) { fill: color-mix(in srgb, var(--paint) var(--shade), var(--diag-surface)); }
.anatomy :deep([data-shade="0"]) { --shade: 78%; }
.anatomy :deep([data-shade="1"]) { --shade: 62%; }
.anatomy :deep([data-shade="2"]) { --shade: 46%; }
.anatomy :deep([data-shade="3"]) { --shade: 30%; }
.anatomy :deep(.iso-line) { fill: none; stroke: var(--diag-muted); stroke-width: .8; stroke-linejoin: round; stroke-linecap: round; }
.anatomy :deep([data-tone="hi"]) { stroke: var(--diag-ink-2); }
.anatomy :deep([data-tone="faint"]) { stroke: var(--diag-rule-strong); }
.anatomy .glass { stroke: var(--diag-ink-2); opacity: .7; }
.part.off { opacity: .5; }
.spot { fill: none; stroke: transparent; stroke-width: 2; }
.spot.on { fill: color-mix(in srgb, var(--channel) 14%, transparent); stroke: var(--channel); }
.lamp { fill: var(--diag-rule-strong); }
.lamp.on { fill: var(--channel); }
.token.gone { opacity: 0; }
.wire { fill: none; stroke: var(--diag-rule-strong); stroke-width: 1.6; stroke-linecap: round; }
.tip { fill: var(--diag-rule-strong); }
.link.on .wire { stroke: var(--diag-ink); stroke-width: 2.6; stroke-dasharray: 8 6; }
.link.on .tip { fill: var(--diag-ink); }
text { paint-order: stroke; stroke: var(--diag-bg); stroke-width: 4px; stroke-linejoin: round; }
.name text { font-size: 12.5px; font-weight: 650; fill: var(--diag-ink); }
.flow text { font-size: 11.5px; fill: var(--diag-muted); }
.flow.on text { fill: var(--diag-ink); font-weight: 600; }
.legend { display: flex; gap: 6px; flex-wrap: wrap; padding: 10px 16px; align-items: stretch; }
.legend button { flex: 1 1 110px; padding: 6px 8px; text-align: start; background: none; border: 1px solid var(--rule); border-radius: 8px; cursor: pointer; color: var(--diag-ink); font-size: .82rem; line-height: 1.35; }
.legend button:hover, .legend button[aria-pressed=true] { border-color: var(--channel); background: color-mix(in srgb, var(--channel) 9%, var(--diag-bg)); }
.legend button span::before, .states li::before { content: ''; display: inline-block; margin-inline-end: 5px; background: var(--channel); width: 9px; height: 9px; border-radius: 3px; }
.legend strong { display: block; font-variant-numeric: tabular-nums; }
.legend small { color: var(--muted); font-weight: 600; margin-inline-start: 4px; }
.states { flex-basis: 100%; display: flex; flex-wrap: wrap; gap: 4px 16px; margin: 2px 0 0; padding: 0; list-style: none; font-size: .82rem; color: var(--diag-ink); }
figcaption { border-top: 1px solid var(--rule); background: var(--diag-surface); padding: 12px 16px 16px; }
.controls { margin-bottom: 12px; }
figcaption strong { display: block; margin-bottom: 4px; }
.num { margin-inline-end: 10px; color: var(--muted); font-size: var(--fs-xs); }
@media (prefers-reduced-motion: no-preference) {
  .token { transition: opacity 260ms ease; }
  .link.on .wire { animation: run 700ms linear infinite; }
}
@keyframes run { to { stroke-dashoffset: -14; } }
</style>
