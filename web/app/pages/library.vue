<script setup lang="ts">
definePageMeta({ name: 'library-picker' })
// "Open another library" (and the fallback when the open library is gone).
// First run goes through the welcome flow instead (views/Welcome.vue).
import { computed } from 'vue'
import { useRouter } from 'vue-router'
import LibrarySetup from '~/components/LibrarySetup.vue'
import { app } from '~/stores/app'
import { applyAccent } from '~/lib/color'

const router = useRouter()
applyAccent(null)
const firstRun = computed(() => !app.info?.library)
</script>

<template>
  <div class="page mid picker-page">
    <header class="intro">
      <h1>{{ firstRun ? $t('picker.welcome') : $t('picker.switch') }}</h1>
      <p class="lede">{{ $t('picker.explain') }}</p>
    </header>
    <LibrarySetup @opened="router.push('/')" />
  </div>
</template>

<style scoped>
.intro { margin: 24px 0 26px; }
</style>
