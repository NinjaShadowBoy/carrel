<script setup lang="ts">
import { ref } from 'vue'
import { checkUpdate } from '~/api/client'
import type { UpdateStatus } from '~/api/types'

const checking = ref(false)
const status = ref<UpdateStatus | null>(null)

async function runCheck() {
  if (checking.value) return
  checking.value = true
  try {
    status.value = await checkUpdate(true)
  } catch {
    status.value = { status: 'error', current_version: '', os: '', arch: '' }
  } finally {
    checking.value = false
  }
}

const downloadUrl = () => status.value?.asset?.url ?? status.value?.fallback_asset?.url ?? status.value?.release_url ?? ''
</script>

<template>
  <span class="upd-inline">
    <UButton variant="link" size="xs" class="p-0" :loading="checking" @click="runCheck">
      {{ checking ? $t('update.checking') : $t('update.check') }}
    </UButton>
    <template v-if="status && !checking">
      <UBadge v-if="status.status === 'up_to_date'" color="success" variant="soft" size="xs">
        {{ $t('update.upToDate') }}
      </UBadge>
      <template v-else-if="status.status === 'update_available'">
        <UBadge color="primary" variant="soft" size="xs">
          {{ $t('update.available', { version: status.latest_version ?? '' }) }}
        </UBadge>
        <UButton v-if="downloadUrl()" :href="downloadUrl()" target="_blank" rel="noopener noreferrer" variant="link" size="xs" class="p-0" icon="i-lucide-download">
          {{ $t('update.download') }}
        </UButton>
      </template>
      <span v-else-if="status.status === 'offline'" class="muted">{{ $t('update.offline') }}</span>
      <span v-else class="muted">{{ $t('update.error') }}</span>
    </template>
  </span>
</template>

<style scoped>
.upd-inline { display: inline-flex; flex-wrap: wrap; align-items: center; gap: 6px; vertical-align: middle; }
</style>
