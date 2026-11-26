<script setup lang="ts">
import { ref } from 'vue'
import type { GuestInfo, InviteInfo, RemoteStatus } from '../../api/types'
import { fmtRelative } from '../../lib/format'

defineProps<{ status: RemoteStatus; guests: GuestInfo[]; kind: 'phone' | 'guest'; guestBusy: boolean; inviteFor: (invite: InviteInfo) => string }>()
const confirming = defineModel<string | null>('confirming')
const guestConfirm = defineModel<string | null>('guestConfirm')
const dailyAi = defineModel<number>('dailyAi')
const emit = defineEmits<{
  revoke: [id: string]
  rename: [id: string, name: string]
  cancelInvite: [id: string]
  removeGuest: [learner: string]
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
  <section v-if="status.devices.length && (!status.running || kind === 'phone')" class="section-block">
    <div class="section-title-row"><h3>{{ $t('phone.devices') }}</h3><UBadge color="neutral" variant="soft" size="xs" class="num">{{ status.devices.length }}</UBadge></div>
    <ul class="dev-list">
      <li v-for="device in status.devices" :key="device.id"><div class="grow">
        <form v-if="renamingId === device.id" class="flex items-center gap-1.5" @submit.prevent="saveRename(device.id)">
          <UInput v-model="renameDraft" size="xs" class="flex-1" :aria-label="$t('phone.deviceName')" autofocus />
          <UButton type="submit" size="xs" color="primary" :disabled="!renameDraft.trim()">{{ $t('lifecycle.save') }}</UButton>
          <UButton type="button" size="xs" variant="ghost" @click="renamingId = null">{{ $t('common.cancel') }}</UButton>
        </form>
        <template v-else>
          <div class="dev-head"><strong>{{ device.name }}</strong><UBadge color="neutral" variant="soft" size="xs">{{ device.scope === 'study' ? $t('phone.scopeStudy') : device.scope === 'guest' ? $t('phone.scopeGuest') : $t('phone.scopeRead') }}</UBadge></div>
          <p v-if="confirming === device.id" class="small confirm-text" role="alert">{{ $t('phone.revokeBody') }}</p>
          <p v-else class="small muted">{{ $t('phone.lastSeen', { when: fmtRelative(device.last_seen) }) }}<template v-if="device.last_ip"> · {{ device.last_ip }}</template><template v-if="device.learner"> · {{ device.learner }}</template></p>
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

  <section v-if="status.invites?.length" class="section-block">
    <div class="section-title-row"><h3>{{ $t('phone.invites') }}</h3><UBadge color="neutral" variant="soft" size="xs" class="num">{{ status.invites.length }}</UBadge></div>
    <ul class="dev-list"><li v-for="invite in status.invites" :key="invite.id"><div class="grow"><strong>{{ inviteFor(invite) }}</strong><p class="small muted">{{ $t('phone.inviteExpires', { when: fmtRelative(invite.expires) }) }}</p></div><UButton color="error" variant="ghost" size="xs" @click="emit('cancelInvite', invite.id)">{{ $t('phone.cancelInvite') }}</UButton></li></ul>
  </section>

  <section v-if="status.running && kind === 'guest'" class="section-block">
    <div class="section-title-row"><h3>{{ $t('phone.guests') }}</h3><UBadge v-if="guests.length" color="neutral" variant="soft" size="xs" class="num">{{ guests.length }}</UBadge></div>
    <ul v-if="guests.length" class="dev-list"><li v-for="guest in guests" :key="guest.learner"><div class="grow">
      <div class="dev-head"><strong>{{ guest.devices[0]?.name || guest.learner }}</strong><UBadge color="neutral" variant="soft" size="xs">{{ $t('phone.scopeGuest') }}</UBadge></div>
      <p v-if="guestConfirm === guest.learner" class="small confirm-text" role="alert">{{ $t('phone.removeGuestBody') }}</p>
      <p v-else class="small muted">{{ $t('phone.guestAiToday', { n: guest.ai_used_today }) }} · {{ guest.devices.length ? $t('phone.guestDevices', { n: guest.devices.length }) : $t('phone.guestNoDevices') }}<template v-if="!guest.has_data"> · {{ $t('phone.guestNoData') }}</template></p>
    </div><div class="item-actions">
      <template v-if="guestConfirm === guest.learner"><UButton color="error" size="xs" :loading="guestBusy" @click="emit('removeGuest', guest.learner)">{{ $t('phone.removeGuestConfirm') }}</UButton><UButton color="neutral" variant="ghost" size="xs" @click="guestConfirm = null">{{ $t('common.cancel') }}</UButton></template>
      <UButton v-else color="error" variant="ghost" size="xs" @click="guestConfirm = guest.learner">{{ $t('phone.removeGuest') }}</UButton>
    </div></li></ul>
    <p v-else class="small muted">{{ $t('phone.noGuests') }}</p>
    <div class="cap-row"><div class="grow"><label for="guest-daily-ai" class="label cap-label">{{ $t('phone.guestDaily') }}</label><p class="hint cap-hint">{{ $t('phone.guestDailyHint') }}</p></div><UInputNumber id="guest-daily-ai" v-model="dailyAi" :min="0" :max="200" size="sm" class="cap-input" /></div>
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
.cap-row { display: flex; align-items: center; justify-content: space-between; gap: 14px; padding: 12px 14px; background: var(--surface-2); border: 1px solid var(--rule); border-radius: var(--radius); }
.cap-label { margin: 0; }
.cap-hint { margin: 2px 0 0; }
.cap-input { width: 120px; flex: none; }
@media (max-width: 560px) { .cap-row { flex-direction: column; align-items: stretch; } .cap-input { width: 100%; } .dev-list li { flex-wrap: wrap; } }
</style>
