<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { api } from '~/api/client'
import type { StudyDays } from '~/api/types'
import { app, onDevice, saveSettings } from '~/stores/app'
import { useUiStore } from '~/stores/ui'
import { onChanged } from '~/stores/jobs'
import { reportError } from '~/stores/toasts'
import CarrelSegmented from '../ui/CarrelSegmented.vue'

const { t, locale } = useI18n()
const data = ref<StudyDays>()
const goals = [1, 3, 5, 10] as const
const items = goals.map(n => ({ value: String(n), label: String(n) }))
const goal = computed(() => goals.find(n => n === app.info?.settings.daily_goal) ?? 3)
const count = computed(() => data.value?.days.at(-1)?.count ?? 0)
const weekdays = computed(() => new Intl.DateTimeFormat(locale.value, { timeZone: 'UTC', weekday: 'narrow' }))
const saving = ref(false)

async function commit(value: string) {
  const daily_goal = goals.find(n => String(n) === value)
  if (!daily_goal || saving.value) return
  saving.value = true
  try {
    await saveSettings({ daily_goal })
  } catch (e) {
    reportError(e, t('settings.saveFailed'))
  } finally { saving.value = false }
}

let request = 0
let midnight: ReturnType<typeof setTimeout>
async function refresh() {
  const current = ++request
  clearTimeout(midnight)
  if (!app.info?.library || document.hidden) return
  midnight = setTimeout(refresh, 86_400_000 - Date.now() % 86_400_000 + 100)
  try {
    const next = await api.studyDays()
    if (request === current) data.value = next
  } catch {
    // A disconnected device has no current streak to display.
    if (request === current) data.value = undefined
  }
}
watch(() => app.info?.library?.path, () => { data.value = undefined; void refresh() }, { immediate: true })
watch(() => useUiStore().studyRevision, refresh)
document.addEventListener('visibilitychange', refresh)
onChanged(e => { if (['lesson', 'exam', 'library'].includes(e.what)) void refresh() })
onBeforeUnmount(() => {
  request++
  document.removeEventListener('visibilitychange', refresh)
  clearTimeout(midnight)
})
</script>

<template>
  <div v-if="data" class="daily">
    <div class="streak" :class="{ active: count > 0 }">
      <UIcon name="i-lucide-flame" class="size-5" aria-hidden="true" />
      {{ data.streak ? $t('rewards.streak', data.streak) : $t('rewards.start') }}
    </div>
    <div class="week">
      <span v-for="day in data.days" :key="day.date" :class="{ studied: day.count }"
        :title="day.date + ' · ' + $t('rewards.steps', day.count)">
        <UIcon v-if="day.count" name="i-lucide-check" class="size-4" aria-hidden="true" />
        <template v-else>{{ weekdays.format(new Date(day.date)) }}</template>
      </span>
    </div>
    <UPopover :content="{ align: 'end', sideOffset: 6 }">
      <UButton size="sm" color="neutral" variant="ghost" trailing-icon="i-lucide-chevron-down" class="goal">
        <UIcon :name="count >= goal ? 'i-lucide-circle-check-big' : 'i-lucide-target'" class="size-4" aria-hidden="true" />
        {{ $t(count >= goal ? 'rewards.reached' : 'rewards.goal') }}
        <b class="num">{{ count }}/{{ goal }}</b>
      </UButton>
      <template #content>
        <div class="details">
          <strong>{{ $t('rewards.goal') }}</strong>
          <p>{{ $t('rewards.explain') }}</p>
          <CarrelSegmented v-if="!onDevice()" :items="items" :model-value="String(goal)" size="sm"
            :disabled="saving" :aria-label="$t('rewards.goal')" @update:model-value="commit" />
          <small>{{ $t('rewards.rule') }}</small>
        </div>
      </template>
    </UPopover>
  </div>
</template>

<style scoped>
.daily, .streak, .week { display: flex; align-items: center; gap: 8px; }
.daily { flex: 1 1 100%; justify-content: space-between; padding: 10px 20px; border-top: 1px solid var(--rule); flex-wrap: wrap; }
.streak { font: 600 var(--fs-sm) var(--sans); color: var(--ink); }
.streak > span { color: var(--warn); }
.active > span { background: linear-gradient(0deg,#f27d17,#f3b428); }
.week { gap: 5px; }
.week > span { display: grid; place-items: center; border-radius: 50%; width: 25px; height: 25px; background: var(--surface-2); color: var(--muted); font: 550 var(--fs-xs) var(--sans); }
.week > .studied { background: var(--ok-soft); color: var(--ok); }
.week > span:last-child { outline: 1.5px solid currentColor; outline-offset: 1px; }
.details { display: grid; gap: 10px; padding: 18px; width: min(320px, 85vw); color: var(--ink); font: 500 var(--fs-sm)/1.45 var(--sans); }
.details p { margin: 0; color: var(--ink-2); }
.details small { color: var(--muted); }
.details :deep(.c-seg-item) { flex: 1; justify-content: center; min-height: 36px; }
@container overview (max-width: 680px) {
  .daily { gap: 6px; padding: 10px; justify-content: space-evenly; }
  .week { order: 1; flex-basis: 100%; justify-content: center; gap: 10px; }
  .goal { min-height: 40px; }
}
</style>
