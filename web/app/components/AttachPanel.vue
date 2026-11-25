<script setup lang="ts">
// Files attached to the next agent jobs (params.attach). Restricted courses
// rely on it: the AI only reads what is attached.
import { computed, ref } from 'vue'
import MaterialsBrowser from './MaterialsBrowser.vue'
import { useCourse } from '../stores/course'

const ctx = useCourse()
const open = ref(false)
const restricted = computed(() => !!ctx.course.value?.restricted)
</script>

<template>
  <section class="attach" :class="{ restricted }" aria-labelledby="attach-h">
    <div class="a-head">
      <div>
        <h2 id="attach-h">{{ $t('attach.title') }}</h2>
        <p class="small muted">{{ restricted ? $t('attach.restrictedHint') : $t('attach.hint') }}</p>
      </div>
      <UButton size="xs" icon="i-lucide-folder" :aria-expanded="open" @click="open = !open">
        {{ open ? $t('attach.done') : $t('attach.choose') }}
      </UButton>
    </div>
    <ul v-if="ctx.attach.value.length" class="chips">
      <li v-for="p in ctx.attach.value" :key="p" class="flex items-center gap-1">
        <UBadge color="neutral" variant="outline"><span class="mono">{{ p }}</span></UBadge>
        <UButton icon="i-lucide-x" variant="ghost" color="neutral" size="xs" square :aria-label="$t('common.remove')" @click="ctx.attach.value = ctx.attach.value.filter((x) => x !== p)" />
      </li>
    </ul>
    <p v-else class="small none">{{ $t('attach.none') }}</p>
    <MaterialsBrowser v-if="open" v-model="ctx.attach.value" :course="ctx.id.value" selectable class="mb" />
  </section>
</template>

<style scoped>
.attach { border: 1px solid var(--rule-strong); border-radius: var(--radius-s); padding: 14px 16px; margin-bottom: 22px; background: var(--surface); }
.attach.restricted { border-color: color-mix(in srgb, var(--warn) 35%, var(--rule)); background: color-mix(in srgb, var(--warn) 5%, var(--surface)); }
.a-head { display: flex; gap: 12px; justify-content: space-between; align-items: flex-start; flex-wrap: wrap; }
.a-head h2 { margin: 0 0 2px; }
.a-head p { margin: 0; max-width: 60ch; }
.chips { list-style: none; padding: 0; margin: 10px 0 0; display: flex; flex-wrap: wrap; gap: 6px; }
.none { margin: 8px 0 0; color: var(--warn); }
.attach .mb { margin-top: 10px; border: 0; border-radius: 0; background: none; }
</style>
