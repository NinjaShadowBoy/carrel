<script setup lang="ts">
import { ref } from 'vue'
import type { RemoteStatus } from '../../api/types'
import { fmtRelative } from '../../lib/format'

defineProps<{ status: RemoteStatus }>()
const confirming = defineModel<string | null>('confirming')
const emit = defineEmits<{
  revoke: [id: string]
  rename: [id: string, name: string]
}>()

const renamingId = ref<string | null>(null)
const renameDraft = ref('')
function startRename(id: string, current: string) {
  confirming.value = null
  renamingId.value = id
  renameDraft.value = current
}
function saveRename(id: string) {
  const name = renameDraft.value.trim()
  if (!name) return
  emit('rename', id, name)
  renamingId.value = null
}
</script>

<template>
  <section v-if="status.devices.length" class="section-block">
    <div class="section-title-row"><h3>{{ $t('phone.devices') }}</h3><UBadge color="neutral" variant="soft" size="xs" class="num">{{ status.devices.length }}</UBadge></div>
    <ul class="dev-list">
      <li v-for="device in status.devices" :key="device.id"><div class="grow">
        <form v-if="renamingId === device.id" class="flex items-center gap-1.5" @submit.prevent="saveRename(device.id)">
          <UInput v-model="renameDraft" size="xs" class="flex-1" :aria-label="$t('phone.deviceName')" autofocus />
          <UButton type="submit" size="xs" color="primary" :disabled="!renameDraft.trim()">{{ $t('lifecycle.save') }}</UButton>
          <UButton type="button" size="xs" variant="ghost" @click="renamingId = null">{{ $t('common.cancel') }}</UButton>
        </form>
        <template v-else>
          <div class="dev-head"><strong>{{ device.name }}</strong><UBadge color="neutral" variant="soft" size="xs">{{ device.scope === 'study' ? $t('phone.scopeStudy') : $t('phone.scopeRead') }}</UBadge></div>
          <p v-if="confirming === device.id" class="small confirm-text" role="alert">{{ $t('phone.revokeBody') }}</p>
          <p v-else class="small muted">{{ $t('phone.lastSeen', { when: fmtRelative(device.last_seen) }) }}<template v-if="device.last_ip"> · {{ device.last_ip }}</template></p>
        </template>
      </div><div v-if="renamingId !== device.id" class="item-actions">
        <template v-if="confirming === device.id"><UButton color="error" size="xs" @click="emit('revoke', device.id)">{{ $t('phone.revokeConfirm') }}</UButton><UButton color="neutral" variant="ghost" size="xs" @click="confirming = null">{{ $t('common.cancel') }}</UButton></template>
        <template v-else>
          <UButton color="neutral" variant="ghost" size="xs" icon="i-lucide-pencil" :aria-label="$t('lifecycle.renameDevice')" @click="startRename(device.id, device.name)" />
          <UButton color="error" variant="ghost" size="xs" @click="confirming = device.id">{{ $t('phone.revoke') }}</UButton>
        </template>
      </div></li>
    </ul>
  </section>
</template>

<style scoped>
.section-block { display: grid; gap: 10px; }
.section-title-row { display: flex; align-items: center; gap: 8px; }
.section-block h3 { margin: 0; font-size: var(--fs-ui); font-weight: 600; color: var(--ink); }
.dev-list { list-style: none; margin: 0; padding: 0; display: grid; gap: 8px; }
.dev-list li { display: flex; align-items: center; gap: 10px; padding: 10px 12px; background: var(--surface); border: 1px solid var(--rule); border-radius: var(--radius); }
.dev-head { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; }
.dev-list p { margin: 2px 0 0; }
.confirm-text { color: var(--bad); }
.item-actions { display: flex; align-items: center; gap: 4px; flex: none; }
.grow { flex: 1; min-width: 0; }
@media (max-width: 560px) { .dev-list li { flex-wrap: wrap; } }
</style>
