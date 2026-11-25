<script setup lang="ts">
import {
  ColorPicker,
  ColorPickerArea,
  ColorPickerAreaThumb,
  ColorPickerInput,
  ColorPickerSlider,
  ColorPickerSliderThumb,
  ColorPickerSwatches,
  ColorPickerSwatchItem,
} from '@ui-sdk/vue/color-picker'
import { Popover, PopoverContent, PopoverTrigger } from '@ui-sdk/vue/popover'
import { PALETTE } from '../lib/color'
import Icon from './Icon.vue'

const model = defineModel<string>({ required: true })
defineProps<{ label: string; customLabel: string; name?: string; showValue?: boolean }>()
</script>

<template>
  <fieldset class="field swatch-field">
    <legend class="label">{{ label }}</legend>
    <ColorPicker
      :value="model"
      format="hex"
      :name="name || 'course-color'"
      :aria-label="label"
      class="sw-root"
      @value-change="(v) => (model = v)"
    >
      <ColorPickerSwatches :aria-label="label" class="swatches">
        <ColorPickerSwatchItem
          v-for="color in PALETTE"
          :key="color"
          :value="color"
          :title="color"
          class="sw"
        />
      </ColorPickerSwatches>

      <Popover>
        <PopoverTrigger :aria-label="customLabel" :title="customLabel" class="sw custom">
          <Icon name="plus" />
        </PopoverTrigger>
        <PopoverContent side="bottom" align="start" :side-offset="8" class="cp-pop">
          <ColorPickerArea class="cp-area">
            <ColorPickerAreaThumb class="cp-thumb" />
          </ColorPickerArea>
          <ColorPickerSlider channel="hue" class="cp-slider">
            <ColorPickerSliderThumb class="cp-thumb" />
          </ColorPickerSlider>
          <div class="cp-hex-row">
            <span class="cp-preview" :style="{ background: model }" aria-hidden="true"></span>
            <ColorPickerInput :aria-label="customLabel" class="cp-input mono" />
          </div>
        </PopoverContent>
      </Popover>

      <span v-if="showValue" class="mono small muted">{{ model }}</span>
    </ColorPicker>
  </fieldset>
</template>

<style scoped>
.swatch-field { border: 0; padding: 0; margin: 0 0 18px; }
.sw-root { display: flex; flex-wrap: wrap; align-items: center; gap: 10px; }
.swatches { display: flex; flex-wrap: wrap; align-items: center; gap: 10px; }
.sw {
  position: relative;
  width: 34px;
  height: 34px;
  padding: 0;
  border: 0;
  border-radius: 50%;
  background: var(--color-picker-color);
  cursor: pointer;
  display: grid;
  place-items: center;
  box-shadow: inset 0 0 0 1px rgb(0 0 0 / 15%);
  transition: transform var(--t-fast), box-shadow var(--t-fast);
}
.sw:hover { transform: scale(1.06); }
.sw[data-selected] { box-shadow: 0 0 0 2px var(--surface), 0 0 0 4px var(--ink); }
.sw:focus-visible { outline: 2px solid var(--primary); outline-offset: 4px; }
.sw.custom { background: conic-gradient(#d33, #db3, #3b5, #39d, #93d, #d33); color: #fff; }
.sw.custom .ico { width: 16px; height: 16px; filter: drop-shadow(0 0 2px rgb(0 0 0 / 60%)); pointer-events: none; }

.cp-pop {
  z-index: 60;
  width: 236px;
  padding: 12px;
  border-radius: 12px;
  border: 1px solid var(--rule-strong);
  background: var(--surface);
  box-shadow: var(--shadow-pop);
  display: grid;
  gap: 10px;
}
.cp-area {
  position: relative;
  width: 100%;
  height: 140px;
  border-radius: 8px;
  background: var(--color-area-background);
  cursor: crosshair;
  touch-action: none;
}
.cp-slider {
  position: relative;
  width: 100%;
  height: 12px;
  border-radius: 999px;
  background: var(--color-slider-background);
  cursor: ew-resize;
  touch-action: none;
}
.cp-thumb {
  width: 16px;
  height: 16px;
  border-radius: 50%;
  border: 2px solid #fff;
  background: var(--color-picker-color);
  box-shadow: 0 1px 4px rgb(0 0 0 / 45%);
  translate: -50% -50%;
}
.cp-thumb:focus-visible { outline: 2px solid var(--primary); outline-offset: 2px; }
.cp-hex-row { display: flex; align-items: center; gap: 8px; }
.cp-preview {
  width: 24px;
  height: 24px;
  border-radius: 6px;
  border: 1px solid var(--rule-strong);
  flex: none;
}
.cp-input {
  flex: 1;
  min-width: 0;
  height: 30px;
  padding: 0 8px;
  border-radius: 6px;
  border: 1px solid var(--rule-strong);
  background: var(--bg);
  color: var(--ink);
  font-size: var(--fs-sm);
}
.cp-input:focus-visible { outline: 2px solid var(--primary); outline-offset: 1px; }
</style>
