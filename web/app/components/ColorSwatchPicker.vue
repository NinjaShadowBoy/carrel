<script setup lang="ts">
import { PALETTE } from '../lib/color'
import Icon from './Icon.vue'

const model = defineModel<string>({ required: true })
defineProps<{ label: string; customLabel: string; name?: string; showValue?: boolean }>()
</script>

<template>
  <fieldset class="field swatch-field">
    <legend class="label">{{ label }}</legend>
    <div class="swatches">
      <label v-for="color in PALETTE" :key="color" class="sw" :style="{ '--sw': color }" :title="color">
        <input v-model="model" type="radio" :name="name || 'course-color'" :value="color" :aria-label="color" />
      </label>
      <label class="sw custom" :title="customLabel">
        <input v-model="model" type="color" :aria-label="customLabel" />
        <Icon name="plus" />
      </label>
      <span v-if="showValue" class="mono small muted">{{ model }}</span>
    </div>
  </fieldset>
</template>

<style scoped>
.swatch-field { border: 0; padding: 0; margin: 0 0 18px; }
.swatches { display: flex; flex-wrap: wrap; align-items: center; gap: 10px; }
.sw { position: relative; width: 34px; height: 34px; border-radius: 50%; background: var(--sw); cursor: pointer; display: grid; place-items: center; box-shadow: inset 0 0 0 1px rgb(0 0 0 / 15%); }
.sw input[type="radio"] { position: absolute; inset: 0; opacity: 0; cursor: pointer; margin: 0; }
.sw:has(input:checked) { box-shadow: 0 0 0 2px var(--surface), 0 0 0 4px var(--ink); }
.sw:has(input:focus-visible) { outline: 2px solid var(--primary); outline-offset: 4px; }
.sw.custom { background: conic-gradient(#d33, #db3, #3b5, #39d, #93d, #d33); color: #fff; }
.sw.custom input { position: absolute; inset: 0; opacity: 0; cursor: pointer; width: 100%; height: 100%; padding: 0; border: 0; }
.sw.custom .ico { width: 16px; height: 16px; filter: drop-shadow(0 0 2px rgb(0 0 0 / 60%)); pointer-events: none; }
</style>
