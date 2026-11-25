<script setup lang="ts">
// The one question about the commands AI tasks may run (Settings.agent_commands).
// Claude Code asks before each command it was not told it may run, and a
// background task cannot answer: it stops or skips the step (a diagram not
// rendered). Asked once, up front, so tasks then run without the learner.
// card: the question with its two answers (welcome flow, library page);
// inline: the answer as a switch (settings).
import { computed } from 'vue'
import { app, saveSettings } from '../stores/app'
import { reportError } from '../stores/toasts'

const props = withDefaults(defineProps<{ variant?: 'card' | 'inline' }>(), { variant: 'card' })
const value = computed(() => app.info?.settings.agent_commands ?? '')

async function set(v: 'all' | 'carrel') {
  try {
    await saveSettings({ agent_commands: v })
  } catch (e) {
    reportError(e)
  }
}
</script>

<template>
  <section v-if="props.variant === 'card'" class="cmd-card" aria-labelledby="cmd-h">
    <UIcon name="i-lucide-square-terminal" class="mt-0.5 size-5 shrink-0 text-primary" />
    <div class="body">
      <h2 id="cmd-h">{{ $t('agentCommands.title') }}</h2>
      <p class="muted">{{ $t('agentCommands.lead') }}</p>
      <pre class="sample" :aria-label="$t('agentCommands.sampleLabel')">carrel validate "GDGE"
carrel render "lessons/0003-fragmentation/diagrams/allocation.puml"
cd study &amp;&amp; wc -l digest/*.md</pre>
      <p class="small muted">{{ $t('agentCommands.scope') }}</p>
      <div class="actions">
        <UButton color="primary" variant="solid" icon="i-lucide-check" @click="set('all')">
          {{ $t('agentCommands.allow') }}
        </UButton>
        <UButton color="neutral" variant="outline" @click="set('carrel')">{{ $t('agentCommands.restrict') }}</UButton>
      </div>
    </div>
  </section>
  <USwitch
    v-else
    :model-value="value === 'all'"
    :label="$t('agentCommands.switch')"
    :description="$t('agentCommands.switchHint')"
    @update:model-value="set($event ? 'all' : 'carrel')"
  />
</template>

<style scoped>
.cmd-card {
  display: flex; gap: 14px; padding: 16px 18px; margin-bottom: 20px;
  border: 1px solid var(--rule); border-radius: var(--radius-l); background: var(--surface);
}
.body { min-width: 0; flex: 1; }
h2 { margin: 0 0 4px; font-size: var(--fs-ui); font-weight: 600; }
.body p { margin: 0 0 6px; }
.sample { margin: 8px 0 10px; padding: 10px 12px; border-radius: var(--radius); background: var(--surface-2); font: 400 var(--fs-sm)/1.6 var(--mono); white-space: pre-wrap; overflow-wrap: anywhere; }
.actions { display: flex; flex-wrap: wrap; gap: 8px; margin-top: 10px; }
</style>
