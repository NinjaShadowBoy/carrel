<script setup lang="ts">
import { computed } from 'vue'
import { Solid } from '../../lib/anatomy/solid'
import { stacks } from '../../lib/anatomy/stacks'

const props = defineProps<{ values: number[]; overhead: boolean; channel: number }>()
defineEmits<{ select: [index: number] }>()
const art = computed(() => stacks(props.values.length, props.overhead))
</script>

<template>
  <g>
    <path class="shadow" :d="art.shadow" />
    <Solid :paths="art.chassis" tone="mid" />
    <g v-for="(lane, i) in art.lanes" :key="i" class="lane" :class="{ selected: i === channel }"
      :style="{ '--channel': 'var(--diag-cat-' + (i + 1) + ')' }" @click="$emit('select', i)">
      <Solid :paths="lane.panel" class="panel" tone="mid" />
      <template v-for="(token, j) in lane.tokens" :key="j">
        <Solid v-if="j < values[i]" :paths="token.body" class="paint" />
        <path v-else-if="overhead" class="iso-line" data-tone="faint" :d="token.slot" />
      </template>
    </g>
  </g>
</template>
