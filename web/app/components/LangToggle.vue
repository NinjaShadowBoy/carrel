<script setup lang="ts">
import { computed } from 'vue'
import { useCourse, type ContentLang } from '~/stores/course'
import CarrelSegmented from './ui/CarrelSegmented.vue'

const props = withDefaults(defineProps<{ allowBoth?: boolean }>(), { allowBoth: true })
const ctx = useCourse()
const opts = computed<ContentLang[]>(() => {
  const ls = ctx.course.value?.languages ?? []
  const base: ContentLang[] = [...ls].sort()
  return props.allowBoth && ls.length > 1 ? [...base, 'both'] : base
})
const items = computed(() =>
  opts.value.map((o) => ({ label: o === 'both' ? 'FR | EN' : o.toUpperCase(), value: o })),
)
</script>

<template>
  <CarrelSegmented
    v-if="ctx.bilingual.value"
    :model-value="ctx.contentLang.value"
    :items="items"
    size="xs"
    class="lang-toggle"
    :aria-label="$t('lang.contentLanguage')"
    @update:model-value="(v) => (ctx.contentLang.value = v as ContentLang)"
  />
</template>
