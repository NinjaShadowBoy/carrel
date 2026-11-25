<script setup lang="ts">
// Browse a course folder (GET /courses/:id/materials). With `selectable`,
// files can be ticked; the selection is a list of paths relative to the course.
import { onMounted, ref } from 'vue'
import Icon from './Icon.vue'
import { api } from '../api/client'
import type { MaterialsListing } from '../api/types'

const props = withDefaults(defineProps<{ course: string; selectable?: boolean; modelValue?: string[] }>(), {
  selectable: false,
  modelValue: () => [],
})
const emit = defineEmits<{ 'update:modelValue': [v: string[]]; pick: [path: string, dir: boolean] }>()
const listing = ref<MaterialsListing | null>(null)
const error = ref<string | null>(null)

const rel = (name: string) => (listing.value?.path ? `${listing.value.path.replace(/[\\/]+$/, '')}/${name}` : name)
const parent = () => {
  const p = (listing.value?.path ?? '').replace(/[\\/]+$/, '')
  const i = Math.max(p.lastIndexOf('/'), p.lastIndexOf('\\'))
  return i >= 0 ? p.slice(0, i) : ''
}

async function open(path: string) {
  try {
    listing.value = await api.materials(props.course, path)
    error.value = null
  } catch (e) {
    error.value = e instanceof Error ? e.message : String(e)
  }
}
function toggle(p: string) {
  const s = new Set(props.modelValue)
  if (s.has(p)) s.delete(p)
  else s.add(p)
  emit('update:modelValue', [...s])
}
const size = (n: number) =>
  n > 1e6 ? `${(n / 1e6).toFixed(1)} MB` : n > 1e3 ? `${Math.round(n / 1e3)} kB` : `${n} B`
onMounted(() => open(''))
</script>

<template>
  <div class="mb">
    <div class="mb-bar">
      <UButton variant="ghost" color="neutral" square size="xs" icon="i-lucide-folder-up" :disabled="!listing?.path" :aria-label="$t('picker.up')" @click="open(parent())" />
      <span class="mono small path">/{{ listing?.path ?? '' }}</span>
    </div>
    <p v-if="error" class="small" style="color: var(--bad); padding: 8px 12px">{{ error }}</p>
    <ul class="mb-list">
      <li v-if="listing && !listing.entries.length" class="small muted none">{{ $t('picker.empty') }}</li>
      <li v-for="e in listing?.entries ?? []" :key="e.name">
        <button v-if="e.dir" type="button" class="ent" @click="open(rel(e.name))">
          <Icon name="folder" /><span class="nm">{{ e.name }}</span>
        </button>
        <div v-else-if="selectable" class="ent">
          <UCheckbox class="nm" :model-value="modelValue.includes(rel(e.name))" :label="e.name" @update:model-value="toggle(rel(e.name))" />
          <span class="small muted num">{{ size(e.size) }}</span>
        </div>
        <button v-else type="button" class="ent" @click="emit('pick', rel(e.name), false)">
          <span class="ext mono">{{ e.ext.replace('.', '') || '·' }}</span><span class="nm">{{ e.name }}</span><span class="small muted num">{{ size(e.size) }}</span>
        </button>
      </li>
    </ul>
  </div>
</template>

<style scoped>
.mb { border: 1px solid var(--rule-strong); border-radius: var(--radius); background: var(--surface); overflow: hidden; }
.mb-bar { display: flex; align-items: center; gap: 8px; padding: 4px 8px; background: var(--surface-2); border-bottom: 1px solid var(--rule); }
.path { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.mb-list { list-style: none; margin: 0; padding: 2px 0; max-height: 260px; overflow-y: auto; }
.none { padding: 8px 12px; }
.ent { display: flex; align-items: center; gap: 10px; width: 100%; padding: 6px 12px; background: none; border: 0; text-align: left; cursor: pointer; color: var(--ink); font-size: var(--fs-sm); }
.ent:hover { background: var(--primary-soft); }
.ent .ico { width: 16px; height: 16px; color: var(--muted); }
.nm { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.ext { font-size: 10px; color: var(--muted); width: 28px; flex: none; }
</style>
