<script setup lang="ts">
// "Resume" on a failed or cancelled AI task: runs it again, on the AI the
// learner picks (the settings' one by default). The back end hands the new
// run what the failed one did, so it continues instead of starting over.
import { computed, ref } from 'vue'
import type { Job, ProviderId } from '../api/types'
import { app } from '../stores/app'
import { resumeJob } from '../stores/jobs'
import ProviderIcon from './ProviderIcon.vue'

const props = defineProps<{ job: Job }>()
const open = ref(false)
const busy = ref(false)
const provider = ref<ProviderId | undefined>(app.info?.settings.provider)
const model = ref('')

const providerItems = computed(() =>
  (app.info?.providers ?? []).filter((p) => p.available).map((p) => ({ label: p.name, value: p.id as ProviderId })),
)
const modelItems = computed(() => app.info?.providers.find((p) => p.id === provider.value)?.models ?? [])

function pickProvider(v: unknown) {
  provider.value = v as ProviderId
  model.value = ''
}

async function go() {
  busy.value = true
  const j = await resumeJob(props.job.id, provider.value ?? '', model.value.trim())
  busy.value = false
  if (j) open.value = false
}
</script>

<template>
  <UPopover v-model:open="open">
    <UButton size="xs" variant="soft" icon="i-lucide-rotate-cw">{{ $t('jobs.resume') }}</UButton>
    <template #content>
      <div class="resume">
        <p class="r-title">{{ $t('jobs.resumeTitle') }}</p>
        <p class="r-hint">{{ $t('jobs.resumeHint') }}</p>
        <label class="field">
          <span class="label">{{ $t('jobs.resumeWith') }}</span>
          <USelect :model-value="provider" :items="providerItems" class="w-full" @update:model-value="pickProvider">
            <template v-if="provider" #leading><ProviderIcon :provider="provider" /></template>
            <template #item-leading="{ item }"><ProviderIcon :provider="item.value" /></template>
          </USelect>
        </label>
        <label class="field">
          <span class="label">{{ $t('jobs.resumeModel') }}</span>
          <USelectMenu v-model="model" :items="modelItems" create-item class="w-full" @create="model = $event">
            <template v-if="provider" #leading><ProviderIcon :provider="provider" :size="15" /></template>
            <template v-if="provider" #item-leading><ProviderIcon :provider="provider" :size="14" /></template>
          </USelectMenu>
        </label>
        <UButton color="primary" size="sm" block :loading="busy" :disabled="!provider" @click="go">{{ $t('jobs.resumeGo') }}</UButton>
      </div>
    </template>
  </UPopover>
</template>

<style scoped>
.resume { width: min(300px, 86vw); padding: 12px; display: grid; gap: 8px; }
.r-title { margin: 0; font-weight: 600; }
.r-hint { margin: 0; font-size: var(--fs-sm); color: var(--muted); }
.field { margin: 0; }
</style>
