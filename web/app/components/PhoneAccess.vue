<script setup lang="ts">
// "Use on your phone" (PC only). One path up front: turn phone access on,
// scan the QR code (Wi-Fi by default, renewed by itself). Tailscale, the
// network choice and read-only access are folded away.
import { computed, onBeforeUnmount, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { renderSVG } from 'uqr'
import { api } from '../api/client'
import type { DeviceScope, GuestInfo, InviteInfo, Pairing, RemoteStatus } from '../api/types'
import { onChanged } from '../stores/jobs'
import { reportError, toast } from '../stores/toasts'
import { app, saveSettings } from '../stores/app'
import LoadingState from './ui/LoadingState.vue'
import Disclosure from './ui/Disclosure.vue'
import CarrelSegmented from './ui/CarrelSegmented.vue'
import PhonePairingCard from './phone/PhonePairingCard.vue'
import PairedDevicesList from './phone/PairedDevicesList.vue'
import TailscaleSetupSection from './phone/TailscaleSetupSection.vue'

const open = defineModel<boolean>('open', { default: false })
const { t } = useI18n()

const status = ref<RemoteStatus | null>(null)
const busy = ref(false)
const scope = ref<DeviceScope>('study')
const addrUrl = ref('')
const pairing = ref<Pairing | null>(null)
const now = ref(Date.now())
let tick: ReturnType<typeof setInterval> | null = null

// phone (this owner's own device, study or read) vs a guest's device
const kind = ref<'phone' | 'guest'>('phone')
const guests = ref<GuestInfo[]>([])
const guestLearner = ref('') // '' = a new guest

async function load() {
  try {
    status.value = await api.remote()
    guests.value = (await api.guests()).guests
  } catch (e) {
    reportError(e)
  }
}

// Wi-Fi/Ethernet addresses first; virtual adapters only when nothing else.
const addresses = computed(() => {
  const all = status.value?.addresses ?? []
  const good = all.filter((a) => a.kind !== 'virtual')
  return good.length ? good : all
})
const addrItems = computed(() =>
  addresses.value.map((a) => ({ label: `${a.interface} · ${a.ip || a.url}`, value: a.url })),
)
// Default to Wi-Fi. Tailscale HTTPS only once a phone is on the tailnet:
// before that, its QR code would not open on the phone.
watch(addresses, (as) => {
  if (as.some((a) => a.url === addrUrl.value)) return
  const tsReady = (status.value?.tailscale.phones.length ?? 0) > 0
  const pick = (tsReady && as.find((a) => a.kind === 'tailscale-https')) || as.find((a) => a.kind === 'lan') || as[0]
  addrUrl.value = pick?.url ?? ''
})
// Guests use the public guest address (Tailscale Funnel) when it is open:
// it works from anywhere, without Tailscale on their side.
const viaFunnel = computed(() => kind.value === 'guest' && !!status.value?.tailscale.funnel_url)
const baseUrl = computed(() => (viaFunnel.value ? status.value!.tailscale.funnel_url! : addrUrl.value))
function linkFor(code: string) {
  return `${baseUrl.value.replace(/\/$/, '')}/#/pair?code=${encodeURIComponent(code)}`
}
const via = computed(() => {
  if (viaFunnel.value) return t('phone.viaFunnel')
  const a = addresses.value.find((x) => x.url === addrUrl.value)
  if (!a) return ''
  if (a.kind === 'tailscale-https') return t('phone.viaTailscale')
  if (a.kind === 'lan') return t('phone.viaWifi', { name: a.interface })
  return t('phone.viaOther', { name: a.interface })
})

const pairUrl = computed(() => (pairing.value && baseUrl.value ? linkFor(pairing.value.code) : ''))

// Invite link: a separate single-use code that lasts 7 days, for a
// computer or a phone without a camera. It is sent by message, so the QR
// code on screen (5 minutes) would expire before it is opened.
const inviteLink = ref('')
const inviting = ref(false)
async function copyInvite() {
  inviting.value = true
  try {
    const g = kind.value === 'guest'
    const inv = await api.newInvite(g ? 'guest' : scope.value, g ? guestLearner.value || undefined : undefined)
    inviteLink.value = linkFor(inv.code)
    status.value = await api.remote()
    try {
      await navigator.clipboard.writeText(inviteLink.value)
      toast({ kind: 'ok', title: t('phone.linkCopied') })
    } catch {
      // no clipboard: the link shows selected below the QR code
    }
  } catch (e) {
    reportError(e)
  } finally {
    inviting.value = false
  }
}
function selectAll(e: Event) {
  ;(e.target as HTMLInputElement).select()
}
async function cancelInvite(id: string) {
  try {
    status.value = await api.cancelInvite(id)
  } catch (e) {
    reportError(e)
  }
}
function inviteFor(i: InviteInfo) {
  if (i.scope !== 'guest') return i.scope === 'study' ? t('phone.scopeStudy') : t('phone.scopeRead')
  const g = guests.value.find((x) => x.learner === i.learner)
  return i.learner ? t('phone.inviteGuestOf', { name: g?.devices[0]?.name || i.learner }) : t('phone.inviteNewGuest')
}
const qrSvg = computed(() =>
  pairUrl.value ? renderSVG(pairUrl.value, { border: 2, ecc: 'M', whiteColor: '#fff', blackColor: '#000' }) : '',
)
const secondsLeft = computed(() =>
  pairing.value ? Math.max(0, Math.round((Date.parse(pairing.value.expires) - now.value) / 1000)) : 0,
)
const expired = computed(() => !!pairing.value && secondsLeft.value === 0)
// The QR address is HTTPS (Tailscale) or plain HTTP (home network).
const https = computed(() => addrUrl.value.startsWith('https://'))
const ts = computed(() => status.value?.tailscale ?? null)
// The phone joins the tailnet on its own: look again every 5 s meanwhile.
const appQr = renderSVG('https://tailscale.com/download', { border: 2, ecc: 'M', whiteColor: '#fff', blackColor: '#000' })
const phoneNames = computed(() =>
  (ts.value?.phones ?? []).map((p) => (p.online ? p.name : `${p.name} (${t('phone.offline')})`)).join(', '),
)
let phonePoll: ReturnType<typeof setInterval> | null = null
watch(
  () => open.value && !!ts.value?.running && !ts.value.phones.length,
  (on) => {
    if (phonePoll) clearInterval(phonePoll)
    phonePoll = on
      ? setInterval(() => void api.remote(true).then((st) => (status.value = st)).catch(() => null), 5000)
      : null
  },
)
onBeforeUnmount(() => {
  if (phonePoll) clearInterval(phonePoll)
})

async function setLan(on: boolean) {
  busy.value = true
  try {
    status.value = await api.saveRemote({ local_only: !on })
  } catch (e) {
    reportError(e)
  } finally {
    busy.value = false
  }
}

async function setEnabled(on: boolean) {
  busy.value = true
  try {
    status.value = await api.saveRemote({ enabled: on })
    if (!on) pairing.value = null
  } catch (e) {
    reportError(e)
  } finally {
    busy.value = false
  }
}

async function showCode() {
  try {
    const g = kind.value === 'guest'
    pairing.value = await api.newPairing(g ? 'guest' : scope.value, g ? guestLearner.value || undefined : undefined)
    now.value = Date.now()
  } catch (e) {
    reportError(e)
  }
}

// The QR code shows as soon as phone access is on, and a new one replaces
// it when it expires or when who it is for changes.
const justPaired = ref('')
watch(
  () => open.value && !!status.value?.running && !!addrUrl.value && !pairing.value && !justPaired.value,
  (want) => {
    if (want) void showCode()
  },
)
watch(expired, (e) => {
  if (e && open.value) void showCode()
})
watch([scope, kind, guestLearner], () => {
  inviteLink.value = ''
  if (pairing.value) void showCode()
})
function pairAnother() {
  justPaired.value = ''
}

async function hideCode() {
  if (!pairing.value) return
  pairing.value = null
  await api.cancelPairing().catch(() => null)
}

// Revoking asks inline in the row: a confirm dialog cannot open over this one.
const confirming = ref<string | null>(null)
async function revoke(id: string) {
  confirming.value = null
  try {
    status.value = await api.revokeDevice(id)
  } catch (e) {
    reportError(e)
  }
}
async function renameDevice(id: string, name: string) {
  try {
    status.value = await api.renameDevice(id, name)
    toast({ kind: 'ok', title: t('lifecycle.deviceRenamed') })
  } catch (e) {
    reportError(e)
  }
}

// Removing a guest revokes their devices and deletes their progress.
const guestConfirm = ref<string | null>(null)
const guestBusy = ref(false)
async function removeGuest(learner: string) {
  guestConfirm.value = null
  guestBusy.value = true
  try {
    await api.removeGuest(learner)
    await load()
  } catch (e) {
    reportError(e)
  } finally {
    guestBusy.value = false
  }
}

// "Continue an existing guest": label a profile by its first device name.
const guestItems = computed(() => [
  { label: t('phone.guestNew'), value: '' },
  ...guests.value.map((g) => ({ label: g.devices[0]?.name || g.learner, value: g.learner })),
])
const guestContinue = computed<string>({
  get: () => guestLearner.value,
  set: (v) => (guestLearner.value = String(v ?? '')),
})
const kindTab = computed<string | number>({
  get: () => kind.value,
  set: (v) => (kind.value = v as 'phone' | 'guest'),
})
const kindItems = computed(() => [
  { label: t('phone.kindPhone'), value: 'phone', icon: 'i-lucide-smartphone' },
  { label: t('phone.kindGuest'), value: 'guest', icon: 'i-lucide-user-plus' },
])

// settings.guest_daily_ai: missing means the backend default (20), 0 = none.
const dailyAi = computed({
  get: () => app.info?.settings.guest_daily_ai ?? 20,
  set: (v: number | undefined) => {
    if (v === undefined) return
    void saveSettings({ guest_daily_ai: v }).catch(reportError)
  },
})

// A phone paired (or unpaired itself): refresh, and close the QR code.
onChanged(async (e) => {
  if (e.what !== 'devices' || !open.value) return
  const before = new Set(status.value?.devices.map((d) => d.id))
  await load()
  const added = status.value?.devices.find((d) => !before.has(d.id))
  if (added) {
    justPaired.value = added.name
    void hideCode()
    toast({ kind: 'ok', title: t('phone.pairedToast', { name: added.name }) })
  }
})

watch(open, (o) => {
  if (o) {
    void load()
    // a setup started earlier keeps showing its progress
    tick = setInterval(() => (now.value = Date.now()), 1000)
  } else {
    void hideCode()
    justPaired.value = ''
    inviteLink.value = ''
    if (tick) clearInterval(tick)
    tick = null
  }
}, { immediate: true })
onBeforeUnmount(() => {
  if (tick) clearInterval(tick)
  void hideCode()
})

const readOnly = computed({
  get: () => scope.value === 'read',
  set: (v: boolean) => (scope.value = v ? 'read' : 'study'),
})
</script>

<template>
  <UModal v-model:open="open" :title="$t('phone.title')" :description="$t('phone.intro')" :ui="{ content: 'max-w-xl' }">
    <template #body>
      <div v-if="!status" class="loading-wrap">
        <LoadingState :label="$t('common.loading')" />
      </div>
      <div v-else class="phone">
        <!-- Off: calm, focused activation state -->
        <section v-if="!status.running" class="off-card">
          <div class="off-icon" aria-hidden="true">
            <UIcon name="i-lucide-smartphone" class="w-5 h-5" />
          </div>
          <div class="off-body">
            <p class="off-lead">{{ $t('phone.offLead') }}</p>
            <UButton color="primary" size="md" icon="i-lucide-smartphone" :loading="busy" @click="setEnabled(true)">
              {{ $t('phone.turnOn') }}
            </UButton>
          </div>
        </section>
        <!-- On -->
        <template v-else>
          <!-- Mode switcher + active status -->
          <div v-if="!justPaired" class="top-bar">
            <CarrelSegmented
              :model-value="String(kindTab)"
              :items="kindItems"
              size="sm"
              :aria-label="$t('phone.title')"
              @update:model-value="kindTab = $event"
            />
            <span v-if="via" class="via-pill" :class="{ secure: https || viaFunnel }">
              <UIcon :name="viaFunnel ? 'i-lucide-globe' : https ? 'i-lucide-lock' : 'i-lucide-wifi'" class="w-3.5 h-3.5 shrink-0" />
              <span class="truncate">{{ viaFunnel ? $t('phone.funnelOn').replace(/:$/, '') : https ? 'Tailscale' : 'Wi-Fi' }}</span>
            </span>
          </div>

          <!-- Guest profile picker: only shown when existing guests exist -->
          <label v-if="!justPaired && kind === 'guest' && guests.length > 0" class="field compact-field">
            <span class="label">{{ $t('phone.guestContinue') }}</span>
            <USelect v-model="guestContinue" :items="guestItems" class="w-full" />
            <span class="hint">{{ $t('phone.guestContinueHint') }}</span>
          </label>

          <!-- Primary pairing surface (unbroken v-if / v-else-if / v-else chain) -->
          <PhonePairingCard
            :just-paired="justPaired"
            :pair-url="pairUrl"
            :qr-svg="qrSvg"
            :via="via"
            :kind="kind"
            :read-only="readOnly"
            :inviting="inviting"
            :invite-link="inviteLink"
            :has-address="!!addrItems.length"
            :lan="status.lan"
            @pair-another="pairAnother"
            @copy-invite="copyInvite"
            @select-all="selectAll"
          />

          <TailscaleSetupSection
            v-if="kind === 'guest' && !justPaired"
            :status="status"
            kind="guest"
            :phone-names="phoneNames"
            :app-qr="appQr"
            @status-updated="status = $event"
          />

        </template>
        <UAlert v-if="status.error" color="error" icon="i-lucide-circle-alert" role="alert" :description="status.error" />

        <!-- Paired devices (shown on phone tab, or whenever off and devices exist) -->
        <PairedDevicesList
          :status="status"
          :guests="guests"
          :kind="kind"
          v-model:confirming="confirming"
          v-model:guest-confirm="guestConfirm"
          v-model:daily-ai="dailyAi"
          :guest-busy="guestBusy"
          :invite-for="inviteFor"
          @revoke="revoke"
          @rename="renameDevice"
          @cancel-invite="cancelInvite"
          @remove-guest="removeGuest"
        />

        <!-- Tailscale setup and network options -->
        <div v-if="status.running" class="disclosures">
          <TailscaleSetupSection v-if="kind === 'phone' && !justPaired" :status="status" kind="phone" :phone-names="phoneNames" :app-qr="appQr" @status-updated="status = $event" />

          <Disclosure class="more" tone="strong" :label="$t('phone.moreOptions')">
            <div class="opts">
              <UCheckbox v-if="kind !== 'guest'" v-model="readOnly" :label="$t('phone.readOnlyOption')" :description="$t('phone.scopeReadHint')" />
              <label v-if="addrItems.length > 1" class="field">
                <span class="label">{{ $t('phone.address') }}</span>
                <USelect v-model="addrUrl" :items="addrItems" class="w-full" />
                <span class="hint">{{ $t('phone.addressHint') }}</span>
              </label>
              <p v-if="!https" class="small muted">{{ $t('phone.networkWarning') }}</p>
              <USwitch
                v-if="ts?.serving"
                :model-value="status.lan"
                :loading="busy"
                :label="$t('phone.lanAccess')"
                :description="$t('phone.lanAccessHint')"
                @update:model-value="setLan($event)"
              />
              <div class="turnoff-row">
                <UButton color="error" variant="soft" size="sm" icon="i-lucide-power-off" :loading="busy" @click="setEnabled(false)">
                  {{ $t('phone.turnOff') }}
                </UButton>
              </div>
            </div>
          </Disclosure>
        </div>
      </div>
    </template>
  </UModal>
</template>

<style scoped>
.loading-wrap { padding: 12px 0; }
.phone { display: grid; gap: 16px; }
.off-card { display: flex; gap: 14px; align-items: flex-start; padding: 16px; background: var(--surface-2); border: 1px solid var(--rule); border-radius: var(--radius-l); }
.off-icon { display: grid; place-items: center; width: 38px; height: 38px; border-radius: var(--radius); background: var(--surface); border: 1px solid var(--rule); color: var(--primary); flex: none; }
.off-body { display: grid; gap: 12px; justify-items: start; min-width: 0; }
.off-lead { margin: 0; color: var(--ink-2); line-height: 1.5; }
.top-bar { display: flex; align-items: center; justify-content: space-between; gap: 10px; flex-wrap: wrap; }
.via-pill { display: inline-flex; align-items: center; gap: 6px; padding: 4px 10px; border-radius: 999px; border: 1px solid var(--rule); background: var(--surface-2); color: var(--muted); font-size: var(--fs-xs); font-weight: 500; max-width: 100%; }
.via-pill.secure { border-color: color-mix(in srgb, var(--ok) 32%, var(--rule)); background: var(--ok-soft); color: var(--ok); }
.compact-field { margin: 0; }
.disclosures { display: grid; gap: 10px; border-top: 1px solid var(--rule); padding-top: 12px; }
.more { border-top: 0; padding-top: 0; }
.opts { display: grid; gap: 14px; padding-top: 4px; }
.opts .field { margin: 0; }
.turnoff-row { padding-top: 6px; border-top: 1px solid var(--rule); display: flex; justify-content: flex-start; }
.phone, .phone :deep(*) { min-width: 0; }
.phone :deep(input[readonly]) { text-overflow: ellipsis; }
</style>