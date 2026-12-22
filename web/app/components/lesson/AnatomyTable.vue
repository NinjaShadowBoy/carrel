<script setup lang="ts">
import type { AnatomyModel } from '../../lib/anatomy/model'
import QuestionText from '../QuestionText.vue'

defineProps<{ model: AnatomyModel }>()
</script>

<template>
  <div class="table-wrap">
    <table>
      <caption>{{ model.title }} · {{ model.unit }}</caption>
      <thead>
        <tr><th scope="col">{{ model.title }}</th><th v-for="(label, i) in model.channels" :key="i" scope="col">{{ label }}</th></tr>
      </thead>
      <tbody>
        <template v-for="(step, index) in model.steps" :key="index">
          <tr><th scope="row">{{ step.label }}</th><td v-for="(value, i) in step.values" :key="i" class="num">{{ value }}</td></tr>
          <tr><td :colspan="model.channels.length + 1"><QuestionText :t="step.detail" /></td></tr>
        </template>
      </tbody>
    </table>
  </div>
</template>
