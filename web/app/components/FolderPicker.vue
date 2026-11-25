<script setup lang="ts">
// Folder browser over GET /fs/dirs. Emits the folder currently shown.
import { onMounted, ref } from 'vue'
import Icon from './Icon.vue'
import { api } from '../api/client'
import type { DirListing } from '../api/types'
import { isAbsPath, joinPath } from '../lib/paths'

const props = defineProps<{ start?: string }>()
const emit = defineEmits<{ change: [path: string]; listing: [l: DirListing] }>()

const listing = ref<DirListing | null>(null)
const loading = ref(false)
const error = ref<string | null>(null)
const typed = ref('')

const isAbs = isAbsPath
const label = (d: string) => {
  if (!isAbs(d)) return d
  const parts = d.split(/[\\/]/).filter(Boolean)
  return /^[a-z]:[\\/]?$/i.test(d) ? d : (parts[parts.length - 1] ?? d)
}

async function open(path: string) {
  loading.value = true
  error.value = null
  try {
    listing.value = await api.dirs(path)
    typed.value = listing.value.path
    emit('change', listing.value.path)
    emit('listing', listing.value)
  } catch (e) {
    error.value = e instanceof Error ? e.message : String(e)
  } finally {
    loading.value = false
  }
}

onMounted(() => open(props.start ?? ''))
defineExpose({ open })
</script>

<template>
  <div class="picker">
    <form class="pathbar" @submit.prevent="open(typed)">
      <UButton
        variant="ghost"
        icon="i-lucide-folder-up"
        square
        type="button"
        :disabled="!listing?.path"
        :aria-label="$t('picker.up')"
        :title="$t('picker.up')"
        @click="open(listing?.parent ?? '')"
      />
      <label class="sr-only" for="picker-path">{{ $t('picker.path') }}</label>
      <UInput id="picker-path" v-model="typed" class="path-input" spellcheck="false" autocomplete="off" :placeholder="$t('picker.pathPlaceholder')" />
      <UButton type="submit" size="xs">{{ $t('picker.go') }}</UButton>
    </form>
    <p v-if="error" class="small" style="color: var(--bad)" role="alert">{{ error }}</p>
    <ul class="dirs" :aria-busy="loading" :aria-label="$t('picker.folders')">
      <li v-if="listing && !listing.dirs.length" class="muted small none">{{ $t('picker.empty') }}</li>
      <li v-for="d in listing?.dirs ?? []" :key="d">
        <button type="button" class="dir" @click="open(joinPath(listing!.path, d))">
          <Icon name="folder" />
          <span>{{ label(d) }}</span>
          <span v-if="!listing!.path" class="full small muted mono">{{ d }}</span>
        </button>
      </li>
    </ul>
  </div>
</template>

<style scoped>
.picker { border: 1px solid var(--rule-strong); border-radius: var(--radius); background: var(--surface); overflow: hidden; }
.pathbar { display: flex; gap: 6px; padding: 8px; border-bottom: 1px solid var(--rule); background: var(--surface-2); }
.path-input { flex: 1; min-width: 0; }
.path-input :deep(input) { font-family: var(--mono); font-size: var(--fs-sm); }
.dirs { list-style: none; margin: 0; padding: 4px 0; max-height: 300px; overflow-y: auto; }
.none { padding: 10px 14px; }
.dir {
  display: flex; align-items: center; gap: 10px; width: 100%;
  padding: 7px 14px; border: 0; background: none; text-align: left; cursor: pointer; color: var(--ink);
}
.dir:hover, .dir:focus-visible { background: var(--primary-soft); }
.dir .ico { width: 18px; height: 18px; color: var(--muted); flex: none; }
.dir .full { margin-left: auto; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
</style>
