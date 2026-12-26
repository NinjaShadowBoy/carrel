<script setup lang="ts">
// Butler with a line of his own in a speech bubble. Purely a companion: it
// disappears with him and never carries information found nowhere else.
import type { JobType } from '~/api/types'
import type { ButlerAct } from '~/lib/butlerActs'
import ButlerSpot from './ButlerSpot.vue'
// #slice rewards
import { useButlerVisible } from '~/lib/rewards/butler/visible'
const visible = useButlerVisible()
// #end rewards

withDefaults(defineProps<{ says: string; act?: ButlerAct; job?: JobType | null; size?: number }>(), {
  act: 'idle', job: null, size: 96,
})
</script>

<template>
  <!-- #slice rewards -->
  <div v-if="visible" class="note noprint">
    <ButlerSpot :act="act" :job="job" :size="size" />
    <Transition name="say" mode="out-in" appear>
      <p :key="says" class="bubble">{{ says }}</p>
    </Transition>
  </div>
  <!-- #end rewards -->
</template>

<style scoped>
.note { display: flex; align-items: center; gap: 14px; }
.bubble {
  position: relative; margin: 0; padding: 10px 14px; max-width: 44ch;
  border: 1px solid var(--rule); border-radius: 14px; background: var(--surface); color: var(--ink);
  font: 500 var(--fs-sm)/1.45 var(--sans); text-align: left; text-wrap: pretty;
}
.bubble::before {
  content: ''; position: absolute; left: -6px; top: calc(50% - 5px); width: 10px; height: 10px; rotate: 45deg;
  border: solid var(--rule); border-width: 0 0 1px 1px; background: inherit;
}
@media (prefers-reduced-motion: no-preference) {
  .say-enter-active { transition: opacity 160ms ease, transform 260ms var(--ease-out-quint); transform-origin: left center; }
  .say-leave-active { transition: opacity 90ms ease; }
  .say-enter-from { opacity: 0; transform: scale(.92) translateX(-6px); }
  .say-leave-to { opacity: 0; }
}
</style>
