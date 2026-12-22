<script setup lang="ts">
import { computed, ref } from 'vue'
import { mixer } from '../../lib/anatomy/mixer'
import { Solid } from '../../lib/anatomy/solid'
import type { AnatomyModel } from '../../lib/anatomy/model'
import AnatomyStacks from './AnatomyStacks.vue'
import QuestionText from '../QuestionText.vue'

const props = defineProps<{ model: AnatomyModel }>()
const step = ref(0)
const channel = ref(0)
const baseline = ref<number | null>(null)
const overhead = ref(false)
const art = computed(() => mixer(props.model.channels.length, overhead.value))
const current = computed(() => props.model.steps[step.value])
const maximum = computed(() => Math.max(...props.model.steps.flatMap(s => s.values)) || 1)
const levels = computed(() => current.value.values.map(v => v / maximum.value))
const color = (i: number) => ({ '--channel': `var(--diag-cat-${i + 1})` })
const delta = computed(() => {
  const change = current.value.values[channel.value] - props.model.steps[baseline.value ?? Math.max(step.value - 1, 0)].values[channel.value]
  return `${change > 0 ? '+' : ''}${Number(change.toPrecision(10))}`
})
</script>

<template>
  <figure class="meter no-anchor">
    <header>
      <strong>{{ model.title }}</strong>
      <UButton size="sm" color="neutral" variant="ghost" :icon="overhead ? 'i-lucide-box' : 'i-lucide-panels-top-left'"
        @click="overhead = !overhead">{{ $t(overhead ? 'anatomy.iso' : 'anatomy.top') }}</UButton>
    </header>
    <div class="iso-plate">
      <svg :key="String(overhead)" viewBox="0 0 600 390" class="iso-svg" role="img" :aria-label="model.title">
        <AnatomyStacks v-if="model.view === 'stacks'" :values="current.values" :overhead="overhead" :channel="channel" @select="channel = $event" />
        <g v-else>
          <path class="shadow" :d="art.shadow" />
          <Solid v-for="(foot, i) in art.feet" :key="i" :paths="foot" tone="lo" />
          <Solid :paths="art.chassis" tone="mid">
            <path class="iso-line" :d="art.seam" />
            <path class="iso-line" :d="art.groove" />
          </Solid>
          <g v-for="(rail, i) in art.rails" :key="i">
            <Solid :paths="rail.body" tone="mid" />
            <path class="slot" :d="rail.vents" />
          </g>
          <g v-for="(lane, i) in art.lanes" :key="i" class="lane" :class="{ selected: i === channel }"
            :style="color(i)" @click="channel = i">
            <Solid :paths="lane.panel" class="panel" tone="mid" />
            <path class="iso-line" :d="lane.screws" />
            <path class="iso-line slot" :d="lane.slot" />
            <path class="iso-line" :d="lane.scale.minor" />
            <path class="iso-line" data-tone="hi" :d="lane.scale.major" />
            <path v-for="(lamp, j) in lane.lamps" :key="j" class="lamp" :class="{ on: j < Math.round(10 * levels[i]) }" :d="lamp" />
            <Solid :paths="lane.bezel" />
            <Solid :paths="lane.switch" />
            <path class="lamp" :class="{ on: i === channel }" :d="lane.lamp" />
            <g class="fader" :style="{ transform: art.offset(levels[i]) }">
              <Solid :paths="lane.carriage" />
              <Solid :paths="lane.cap" class="paint" />
              <path class="iso-line" :d="lane.grip" />
              <path class="mark" :d="lane.indicator" />
            </g>
            <Solid :paths="lane.pad" />
            <Solid :paths="lane.badge" class="paint" />
          </g>
        </g>
      </svg>
    </div>
    <div class="legend">
      <button v-for="(label, i) in model.channels" :key="i" type="button" :style="color(i)" :aria-pressed="channel === i" @click="channel = i">
        <span>{{ label }}</span><strong>{{ current.values[i] }} {{ model.unit }}</strong>
      </button>
    </div>
    <div class="readout" aria-live="polite">
      <span>{{ $t('anatomy.hint') }}</span>
      <UButton size="xs" color="neutral" variant="outline" :aria-pressed="baseline !== null"
        @click="baseline = baseline === null ? step : null">{{ $t(baseline === null ? 'anatomy.pin' : 'anatomy.unpin') }}</UButton>
      <span v-if="step || baseline !== null">{{ baseline === null ? $t('anatomy.delta') : $t('anatomy.from', { label: model.steps[baseline].label }) }} · {{ model.channels[channel] }} <b>{{ delta }} {{ model.unit }}</b></span>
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
.meter { margin: 1.4em 0; border-radius: var(--radius-l); border: 1px solid var(--rule); background: var(--diag-bg); font: 450 .94rem/1.5 var(--sans); overflow: hidden; overflow-wrap: anywhere; }
header, .controls, .readout { display: flex; justify-content: space-between; align-items: center; gap: 12px; }
header, .readout { padding: 12px 16px; flex-wrap: wrap; }
header { border-bottom: 1px solid var(--rule); }
.iso-plate { background: radial-gradient(var(--diag-rule) .8px, transparent 1px) center / 14px 14px; }
.iso-svg { display: block; margin: auto; width: min(100%, 520px); }
.meter :deep(.shadow) { fill: var(--diag-ink); filter: blur(7px); opacity: .14; }
.meter :deep(.iso-solid) { --paint: var(--diag-muted); }
.meter :deep(.paint) { --paint: var(--channel); }
.meter :deep(.iso-fill) { fill: var(--diag-bg); }
.meter :deep(.iso-top) { fill: color-mix(in srgb, var(--paint) 12%, var(--diag-bg)); }
.meter :deep(.paint .iso-top) { fill: color-mix(in srgb, var(--paint) 75%, var(--diag-bg)); }
.meter :deep(.iso-shade) { fill: color-mix(in srgb, var(--paint) var(--shade), var(--diag-surface)); }
.meter :deep([data-shade="0"]) { --shade: 78%; }
.meter :deep([data-shade="1"]) { --shade: 62%; }
.meter :deep([data-shade="2"]) { --shade: 46%; }
.meter :deep([data-shade="3"]) { --shade: 30%; }
.meter :deep(.iso-line) { fill: none; stroke: var(--diag-muted); stroke-width: .8; stroke-linejoin: round; stroke-linecap: round; }
.meter :deep([data-tone="hi"]) { stroke: var(--diag-ink-2); }
.meter :deep([data-tone="faint"]) { stroke: var(--diag-rule-strong); }
.meter :deep(.lane) { cursor: pointer; }
.meter :deep(.lane.selected .panel .iso-edge), .meter :deep(.lane:hover .panel .iso-edge) { stroke: var(--channel); stroke-width: 2; }
.meter :deep(.lane.selected .panel .iso-top) { fill: color-mix(in srgb, var(--channel) 13%, var(--diag-bg)); }
.meter .slot { fill: var(--diag-ink-2); }
.lamp { fill: var(--diag-rule-strong); }
.lamp.on { fill: var(--channel); }
.mark { fill: var(--diag-bg); }
.legend { display: flex; gap: 6px; flex-wrap: wrap; padding-inline: 16px; }
.legend button { flex: 1 1 78px; padding: 6px; border: 1px solid var(--rule); border-radius: 8px; cursor: pointer; color: var(--diag-ink); font-size: .82rem; }
.legend button:hover, .legend button[aria-pressed=true] { border-color: var(--channel); background: color-mix(in srgb, var(--channel) 9%, var(--diag-bg)); }
.legend button span::before { content: ''; display: inline-block; margin-right: 5px; background: var(--channel); width: 9px; height: 9px; border-radius: 3px; }
.legend strong { display: block; font-variant-numeric: tabular-nums; }
.readout { font-size: var(--fs-xs); color: var(--muted); gap: 4px; }
.readout b { margin-inline-start: 4px; color: var(--ink); }
figcaption { border-top: 1px solid var(--rule); background: var(--diag-surface); padding: 12px 16px 16px; }
.controls { margin-bottom: 12px; }
figcaption strong { display: block; margin-bottom: 4px; }
.num { margin-inline-end: 10px; color: var(--muted); font-size: var(--fs-xs); }
@media (prefers-reduced-motion: no-preference) {
  .fader { transition: transform 420ms var(--ease-out-quint); }
  .lamp { transition: fill 250ms ease; }
}
</style>
