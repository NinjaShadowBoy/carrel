<script setup lang="ts">
// Report a problem or send an idea: Carrel fills an email to the author
// that the learner sends from their own mail app or Gmail. Nothing leaves
// the computer until they press Send there. The technical details (version,
// system, AI, the task's error and last steps) have personal paths and
// email addresses removed, and the learner sees them before sending.
import { computed, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import PolishButton from './ui/PolishButton.vue'
import { api } from '../api/client'
import { reportJob, reportOpen } from '../stores/report'
import { reportError } from '../stores/toasts'
import Disclosure from './ui/Disclosure.vue'
import CarrelSegmented from './ui/CarrelSegmented.vue'

const { t } = useI18n()
type Kind = 'bug' | 'idea' | 'critique' | 'change'
const KIND_EN: Record<Kind, string> = { bug: 'Bug', idea: 'Idea', critique: 'Critique', change: 'Change request' }

const kind = ref<Kind>('bug')
const text = ref('')
const withDetails = ref(true)
const details = ref('')
const to = ref('')
const tag = ref('[Carrel report]')
const copied = ref(false)

const open = computed({ get: () => reportOpen.value, set: (v: boolean) => (reportOpen.value = v) })
const kindItems = computed(() => (['bug', 'idea', 'critique', 'change'] as Kind[]).map((k) => ({ label: t(`report.kind.${k}`), value: k })))

// immediate: the header mounts this dialog on its first open, so the
// open = true change happens before the watcher exists.
watch(open, async (o) => {
  if (!o) return
  copied.value = false
  kind.value = 'bug'
  withDetails.value = true
  try {
    const r = await api.report(reportJob.value ?? undefined)
    to.value = r.to
    tag.value = r.tag
    details.value = r.details
  } catch (e) {
    reportError(e)
  }
}, { immediate: true })
watch(kind, (k) => (withDetails.value = k === 'bug'))

// The subject is in English whatever the UI language, so one mail filter
// on the tag sorts every report.
const subject = computed(() => {
  const first = text.value.trim().split('\n')[0].slice(0, 70)
  return `${tag.value} ${KIND_EN[kind.value]}${first ? ': ' + first : ''}`
})
const body = computed(() => {
  let b = text.value.trim()
  if (withDetails.value && details.value) b += `\n\n---\n${details.value}`
  return b
})
// mailto: links longer than about 2000 characters fail in some mail apps:
// the technical part is cut there (Gmail and Copy keep all of it).
const mailto = computed(() => {
  let b = body.value
  if (encodeURIComponent(b).length > 1800) {
    while (b.length > 200 && encodeURIComponent(b).length > 1700) b = b.slice(0, Math.floor(b.length * 0.9))
    b += '\n[…]'
  }
  return `mailto:${to.value}?subject=${encodeURIComponent(subject.value)}&body=${encodeURIComponent(b)}`
})
const gmail = computed(
  () =>
    `https://mail.google.com/mail/?view=cm&fs=1&to=${encodeURIComponent(to.value)}&su=${encodeURIComponent(subject.value)}&body=${encodeURIComponent(body.value)}`,
)
async function copy() {
  try {
    await navigator.clipboard.writeText(`To: ${to.value}\nSubject: ${subject.value}\n\n${body.value}`)
    copied.value = true
  } catch (e) {
    reportError(e)
  }
}
const ready = computed(() => text.value.trim().length > 0 && !!to.value)
</script>

<template>
  <UModal v-model:open="open" :title="$t('report.title')" :description="$t('report.intro')" :ui="{ content: 'max-w-xl', title: 'pe-8' }">
    <template #body>
      <div class="report">
        <CarrelSegmented
          :model-value="kind"
          :items="kindItems"
          size="xs"
          :aria-label="$t('report.kindLabel')"
          @update:model-value="kind = $event as Kind"
        />
        <div class="field">
          <div class="label-row"><label class="label" for="report-message">{{ $t(`report.ask.${kind}`) }}</label><PolishButton v-model="text" kind="report" size="xs" /></div>
          <UTextarea id="report-message" v-model="text" :rows="5" autoresize class="w-full" :placeholder="$t(`report.ph.${kind}`)" />
        </div>
        <USwitch v-model="withDetails" :label="$t('report.details')" :description="$t('report.detailsHint')" />
        <Disclosure v-if="withDetails && details" class="details" :label="$t('report.see')">
          <pre>{{ details }}</pre>
        </Disclosure>
        <div class="actions">
          <UButton color="primary" icon="i-lucide-mail" :to="ready ? mailto : undefined" :disabled="!ready" external>{{ $t('report.mailApp') }}</UButton>
          <UButton variant="outline" icon="i-lucide-external-link" :to="ready ? gmail : undefined" target="_blank" :disabled="!ready">{{ $t('report.gmail') }}</UButton>
          <UButton variant="ghost" :icon="copied ? 'i-lucide-check' : 'i-lucide-copy'" :disabled="!ready" @click="copy">
            {{ copied ? $t('report.copied') : $t('report.copy') }}
          </UButton>
        </div>
        <p v-if="to" class="small muted">{{ $t('report.privacy', { to }) }}</p>
      </div>
    </template>
  </UModal>
</template>

<style scoped>
.label-row { display: flex; align-items: center; justify-content: space-between; gap: 10px; }
.report { display: grid; gap: 14px; }
.field { margin: 0; }
.details pre { white-space: pre-wrap; overflow-wrap: anywhere; font: var(--fs-sm) var(--mono); background: var(--surface-2); border-radius: 8px; padding: 10px; margin: 0; max-height: 240px; overflow: auto; }
.actions { display: flex; flex-wrap: wrap; gap: 8px; }
</style>
