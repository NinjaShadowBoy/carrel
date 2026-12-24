<script setup lang="ts">
// A place for Butler, the only way the app puts him on screen. When he is
// turned off or left out of the build, the slot (or `icon`) shows instead, so
// callers need no check of their own.
import { computed } from 'vue'
import type { JobType } from '~/api/types'
import { actForJob, type ButlerAct } from '~/lib/butlerActs'
// #slice rewards
import { defineAsyncComponent } from 'vue'
import { useButlerVisible } from '~/lib/rewards/butler/visible'
// #end rewards

// Classes belong to him, not to whatever stands in for him.
defineOptions({ inheritAttrs: false })

const props = withDefaults(defineProps<{
  act?: ButlerAct
  /** Show him doing this task; wins over `act`. */
  job?: JobType | null
  size?: number
  /** Head and shoulders, for places under about 60 px. Decorative. */
  bust?: boolean
  icon?: string
}>(), { act: 'idle', job: null, size: 108, icon: undefined })

const doing = computed(() => (props.job ? actForJob(props.job) : props.act))
// #slice rewards
const ButlerFigure = defineAsyncComponent(() => import('./ui/ButlerFigure.vue'))
const visible = useButlerVisible()
// #end rewards
</script>

<template>
  <!-- #slice rewards -->
  <span v-if="visible" v-bind="$attrs" class="butler" :style="{ '--size': `${size}px` }" :data-act="doing">
    <ButlerFigure :act="doing" :bust="bust" />
  </span>
  <template v-else>
  <!-- #end rewards -->
  <slot><UAvatar v-if="icon" :icon="icon" size="lg" /></slot>
  <!-- #slice rewards -->
  </template>
  <!-- #end rewards -->
</template>

<style scoped>
.butler { display: block; flex: none; width: var(--size); aspect-ratio: 1; }
</style>
