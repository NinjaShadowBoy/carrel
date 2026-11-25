<script setup lang="ts">
// Shown on the library page while the selected AI provider cannot run (a
// new install, or a CLI that was removed). One click sets up free models.
import { computed } from 'vue'
import { app, saveSettings } from '../stores/app'
import { installError, installFreeModels, installStep, installing } from '../stores/aiSetup'
import { reportError } from '../stores/toasts'
import ProviderIcon from './ProviderIcon.vue'

// Another provider that is ready, to switch to instead.
const ready = computed(() => app.info?.providers.find((p) => p.available))

async function use(id: string) {
  try {
    await saveSettings({ provider: id as never })
  } catch (e) {
    reportError(e)
  }
}
</script>

<template>
  <section class="ai-setup" aria-labelledby="ai-setup-h">
    <UIcon name="i-lucide-sparkles" class="mt-0.5 size-5 shrink-0 text-primary" />
    <div class="body">
      <h2 id="ai-setup-h">{{ $t('aiSetup.title') }}</h2>
      <p class="muted">{{ $t('aiSetup.lead') }}</p>
      <p v-if="installing" class="small muted" role="status">{{ installStep || $t('aiSetup.starting') }}</p>
      <p v-if="installError" class="small text-error" role="alert">{{ installError }}</p>
      <div class="actions">
        <UButton v-if="ready" color="primary" variant="solid" @click="use(ready.id)">
          <template #leading><ProviderIcon :provider="ready.id" /></template>
          {{ $t('aiSetup.use', { name: ready.name }) }}</UButton>
        <UButton :color="ready ? 'neutral' : 'primary'" :variant="ready ? 'outline' : 'solid'" icon="i-lucide-download" :loading="installing" @click="installFreeModels">
          {{ $t('aiSetup.installFree') }}
        </UButton>
        <UButton to="/settings" variant="ghost">{{ $t('aiSetup.other') }}</UButton>
      </div>
    </div>
  </section>
</template>

<style scoped>
.ai-setup {
  display: flex; gap: 14px; padding: 16px 18px; margin-bottom: 20px;
  border: 1px solid var(--rule); border-radius: var(--radius-l); background: var(--surface);
}
.body { min-width: 0; flex: 1; }
h2 { margin: 0 0 4px; font-size: var(--fs-ui); font-weight: 600; }
.body p { margin: 0 0 6px; }
.actions { display: flex; flex-wrap: wrap; gap: 8px; margin-top: 10px; }
</style>
