<script setup lang="ts">
// Plain labels stay synchronous. Rich labels must also be safe inside links and buttons.
import { defineAsyncComponent } from 'vue'
defineProps<{ text: string; literal?: boolean }>()
const RichText = defineAsyncComponent(() => import('./NoticeText.vue'))
const syntax = /[*_`~$]|\[.+?\]\(|\\[(\[]/
</script>

<template>
  <RichText v-if="!literal && syntax.test(text)" :text="text" />
  <template v-else>{{ text }}</template>
</template>
