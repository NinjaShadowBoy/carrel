<script setup lang="ts">
// Inline provider + model aggregator popover for the assistant composer.
// Lets the learner delegate any chat turn to any installed provider and model.
import { computed, nextTick, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import type { ProviderId } from '~/api/types'
import { useAppStore } from '~/stores/app'
import { useUiStore } from '~/stores/ui'
import ProviderIcon from '../ProviderIcon.vue'

const props = defineProps<{
  provider: ProviderId
  model: string
}>()

const emit = defineEmits<{
  select: [provider: ProviderId, model: string]
}>()

const { t } = useI18n()
const router = useRouter()
const appStore = useAppStore()
const uiStore = useUiStore()

const open = ref(false)
const query = ref('')
const searchEl = ref<HTMLInputElement | null>(null)

const providers = computed(() => appStore.info?.providers ?? [])
const activeProviderInfo = computed(() => providers.value.find((p) => p.id === props.provider))
const displayLabel = computed(() => {
  if (props.model) return props.model.includes('/') ? props.model.split('/').pop()! : props.model
  return activeProviderInfo.value?.name || props.provider
})

interface ModelGroup {
  id: ProviderId
  name: string
  available: boolean
  models: { id: string; label: string; isDefault: boolean; isFree: boolean }[]
}

const groups = computed<ModelGroup[]>(() => {
  const q = query.value.trim().toLowerCase()
  const out: ModelGroup[] = []
  for (const p of providers.value) {
    const rawModels = p.models ?? []
    const items: ModelGroup['models'] = []
    if (p.available) {
      const defLabel = t('assistant.modelDefault')
      if (!q || p.name.toLowerCase().includes(q) || p.id.toLowerCase().includes(q) || defLabel.toLowerCase().includes(q)) {
        items.push({ id: '', label: `${p.name} (${defLabel})`, isDefault: true, isFree: false })
      }
      for (const m of rawModels) {
        if (!q || m.toLowerCase().includes(q) || p.name.toLowerCase().includes(q) || p.id.toLowerCase().includes(q)) {
          const isFree = p.id === 'opencode' && /free/i.test(m)
          items.push({ id: m, label: m, isDefault: false, isFree })
        }
      }
    }
    if (items.length > 0 || (!p.available && (!q || p.name.toLowerCase().includes(q) || p.id.toLowerCase().includes(q)))) {
      out.push({ id: p.id, name: p.name, available: p.available, models: items })
    }
  }
  return out
})

const totalMatches = computed(() => groups.value.reduce((acc, g) => acc + g.models.length, 0))

watch(open, async (v) => {
  if (v) {
    query.value = ''
    await nextTick()
    searchEl.value?.focus()
  }
})

function pick(provider: ProviderId, model: string) {
  emit('select', provider, model)
  open.value = false
}

function goSettings() {
  open.value = false
  uiStore.assistantOpen = false
  void router.push({ name: 'settings' })
}

defineExpose({
  openPicker: () => {
    open.value = true
  },
})
</script>

<template>
  <UPopover v-model:open="open" :content="{ side: 'top', align: 'start', sideOffset: 6 }">
    <button
      type="button"
      class="mp-trigger"
      :title="`${provider}${model ? ' · ' + model : ''} — ${t('assistant.modelPicker')}`"
      :aria-label="t('assistant.modelPicker')"
    >
      <ProviderIcon :provider="provider" :size="13" />
      <span class="mp-trigger-label truncate">{{ displayLabel }}</span>
      <UIcon name="i-lucide-chevron-down" class="size-3 shrink-0 text-muted" aria-hidden="true" />
    </button>

    <template #content>
      <div class="mp-pop">
        <div class="mp-search-wrap">
          <UIcon name="i-lucide-search" class="size-3.5 shrink-0 text-muted" aria-hidden="true" />
          <input
            ref="searchEl"
            v-model="query"
            type="text"
            class="mp-search"
            :placeholder="t('assistant.modelSearch')"
            :aria-label="t('assistant.modelSearch')"
          />
        </div>

        <div class="mp-list">
          <template v-for="g in groups" :key="g.id">
            <div class="mp-group-head">
              <ProviderIcon :provider="g.id" :size="12" />
              <span class="mp-group-name">{{ g.name }}</span>
              <span v-if="!g.available" class="mp-unavail">{{ t('assistant.modelUnavailable') }}</span>
            </div>
            <template v-if="g.available">
              <button
                v-for="m in g.models"
                :key="`${g.id}:${m.id}`"
                type="button"
                class="mp-item"
                :class="{ 'is-active': props.provider === g.id && props.model === m.id }"
                @click="pick(g.id, m.id)"
              >
                <span class="mp-item-label truncate" :class="{ mono: !m.isDefault }">{{ m.label }}</span>
                <span v-if="m.isFree" class="mp-badge">{{ t('assistant.modelFree') }}</span>
                <UIcon
                  v-if="props.provider === g.id && props.model === m.id"
                  name="i-lucide-check"
                  class="size-3.5 shrink-0 text-primary"
                  aria-hidden="true"
                />
              </button>
            </template>
          </template>

          <p v-if="!totalMatches" class="mp-empty">{{ t('assistant.modelNone') }}</p>
        </div>

        <footer class="mp-foot">
          <button type="button" class="mp-settings-btn" @click="goSettings">
            <UIcon name="i-lucide-settings" class="size-3 shrink-0" aria-hidden="true" />
            <span>{{ t('assistant.modelConfigure') }}</span>
          </button>
        </footer>
      </div>
    </template>
  </UPopover>
</template>

<style scoped>
.mp-trigger {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  min-width: 0;
  max-width: min(195px, 46vw);
  height: 26px;
  padding: 0 7px;
  border-radius: 6px;
  border: 1px solid var(--rule);
  background: var(--surface-2);
  color: var(--ink-2);
  font: 500 11.5px/1 var(--sans);
  cursor: pointer;
  transition: border-color var(--t-fast), background-color var(--t-fast), color var(--t-fast);
}
.mp-trigger:hover { border-color: var(--rule-strong); color: var(--ink); }
.mp-trigger-label { max-width: 145px; }

.mp-pop {
  width: 300px;
  max-width: calc(100vw - 24px);
  display: flex;
  flex-direction: column;
  background: var(--surface);
  color: var(--ink);
  border-radius: 9px;
  overflow: hidden;
}
.mp-search-wrap {
  display: flex;
  align-items: center;
  gap: 7px;
  padding: 8px 10px;
  border-bottom: 1px solid var(--rule);
}
.mp-search {
  flex: 1;
  min-width: 0;
  border: 0;
  background: transparent;
  color: var(--ink);
  font: 400 12.5px/1.3 var(--sans);
  outline: none;
}
.mp-list {
  max-height: 280px;
  overflow-y: auto;
  padding: 4px;
  display: flex;
  flex-direction: column;
  gap: 1px;
}
.mp-group-head {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 7px 8px 3px;
  font: 600 10.5px/1 var(--sans);
  letter-spacing: 0.03em;
  text-transform: uppercase;
  color: var(--muted);
}
.mp-group-name { flex: 1; }
.mp-unavail { font-weight: 500; text-transform: none; letter-spacing: 0; opacity: 0.8; }
.mp-item {
  display: flex;
  align-items: center;
  gap: 6px;
  width: 100%;
  padding: 6px 8px;
  border: 0;
  border-radius: 6px;
  background: transparent;
  color: var(--ink);
  font: 400 12px/1.3 var(--sans);
  text-align: left;
  cursor: pointer;
}
.mp-item:hover { background: var(--surface-2); }
.mp-item.is-active { background: var(--primary-soft); color: var(--ink); font-weight: 500; }
.mp-item-label { flex: 1; min-width: 0; }
.mp-badge {
  flex: none;
  padding: 1px 5px;
  border-radius: 4px;
  border: 1px solid var(--rule);
  background: var(--bg);
  color: var(--muted);
  font: 500 10px/1.2 var(--sans);
}
.mp-empty { margin: 12px 8px; font-size: 12px; color: var(--muted); text-align: center; }
.mp-foot {
  border-top: 1px solid var(--rule);
  padding: 4px;
}
.mp-settings-btn {
  display: flex;
  align-items: center;
  gap: 6px;
  width: 100%;
  padding: 6px 8px;
  border: 0;
  border-radius: 6px;
  background: transparent;
  color: var(--muted);
  font: 500 11.5px/1.2 var(--sans);
  cursor: pointer;
}
.mp-settings-btn:hover { background: var(--surface-2); color: var(--ink); }
@media (pointer: coarse) {
  .mp-trigger { height: 40px; padding: 0 10px; }
  .mp-item, .mp-settings-btn { min-height: 40px; }
}
</style>
